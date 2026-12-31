#!/bin/sh
# Run one benchmark phase against the vendored project and print a verify line.
# Usage: sh .bench/run-job.sh <phase> <job>
set -eu

phase=${1:-}
job=${2:-$phase}
if [ -z "$phase" ]; then
  echo "usage: run-job.sh <phase> <job>" >&2
  exit 2
fi

ROOT=$(CDPATH='' cd -- "$(dirname "$0")/.." && pwd)
CHECKOUT="$ROOT"
VENDOR="$ROOT/vendor"
DIST="$ROOT/dist"
LANG_FILE="$ROOT/.bench/language"
LANGUAGE=$(cat "$LANG_FILE")
mkdir -p "$DIST" "$ROOT/.bench/out" "$ROOT/.cache"
# Matrix jobs run together. Platforms disagree on the variable name:
# Lorx, GitHub, act, Forgejo and Woodpecker set MATRIX_VERSION; GitLab sets VERSION.
matrix_raw=${MATRIX_VERSION:-${VERSION:-host}}
matrix=$(printf '%s' "$matrix_raw" | tr -c 'A-Za-z0-9._-' '_')
# Give each process its own temp directory so ripgrep's tests do not delete
# each other's fixtures. Keep it outside the checkout: ripgrep treats a parent
# .git as a repository and applies .gitignore.
tmpdir_key="lorx-bench-${job}-${matrix}-$$"
export TMPDIR="${TMPDIR_BASE:-/tmp}/$tmpdir_key"
export TMP="$TMPDIR"
export TEMP="$TMPDIR"
mkdir -p "$TMPDIR"

# act's self-hosted runner, and some shell executors, run matrix jobs in one
# checkout. Copy the sources into a private tree and keep each entry's caches
# under a versioned directory so the jobs do not share target, node_modules,
# a virtualenv, or a Go cache.
CACHE_ROOT="$ROOT/.cache"
if [ "$matrix" != host ]; then
  # Keep this outside the checkout and out of any dot-directory. Express
  # sendFile refuses paths with a hidden segment, so a tree under .bench
  # makes fixture requests return 404.
  job_root="${TMPDIR_BASE:-/tmp}/lorx-bench-job-${matrix}-$$"
  mkdir -p "$job_root/vendor" "$job_root/.cache"
  (cd "$CHECKOUT/vendor" && tar --exclude=./target --exclude=./node_modules --exclude=./.venv --exclude=./.gocache --exclude=./.gomodcache -cf - .) | (cd "$job_root/vendor" && tar -xf -)
  VENDOR="$job_root/vendor"
  CACHE_ROOT="$job_root/.cache"
  restore_matrix_cache() {
    src=$1
    dst=$2
    if [ -d "$src" ]; then
      mkdir -p "$(dirname "$dst")"
      rm -rf "$dst"
      cp -a "$src" "$dst"
    fi
  }
  case "$LANGUAGE" in
    rust)
      restore_matrix_cache "$CHECKOUT/.cache/cargo/$matrix" "$CACHE_ROOT/cargo"
      restore_matrix_cache "$CHECKOUT/vendor/target/$matrix" "$VENDOR/target"
      ;;
    node)
      restore_matrix_cache "$CHECKOUT/.cache/npm/$matrix" "$CACHE_ROOT/npm"
      ;;
    python)
      restore_matrix_cache "$CHECKOUT/.cache/pip/$matrix" "$CACHE_ROOT/pip"
      ;;
    go)
      restore_matrix_cache "$CHECKOUT/vendor/.gocache/$matrix" "$VENDOR/.gocache"
      restore_matrix_cache "$CHECKOUT/vendor/.gomodcache/$matrix" "$VENDOR/.gomodcache"
      ;;
  esac
elif [ "$LANGUAGE" = node ]; then
  # Express sendFile returns 404 when any path segment is hidden. act's
  # default host workspace is under ~/.cache/act, so run the suite from a
  # visible copy. Dependency caches stay in the checkout.
  hidden=0
  oldifs=$IFS
  IFS=/
  for part in $VENDOR; do
    case "$part" in
      ""|.|..) ;;
      .*) hidden=1 ;;
    esac
  done
  IFS=$oldifs
  if [ "$hidden" -eq 1 ]; then
    job_root="${TMPDIR_BASE:-/tmp}/lorx-bench-job-${job}-$$"
    mkdir -p "$job_root/vendor"
    (cd "$CHECKOUT/vendor" && tar --exclude=./node_modules -cf - .) | (cd "$job_root/vendor" && tar -xf -)
    VENDOR="$job_root/vendor"
  fi
fi

# Idiomatic dependency caches live inside the checkout so Lorx can keep them
# with cache: and the other platforms can restore the same paths.
# Keep the rustup toolchain home even when a runner rewrites HOME.
if [ -z "${RUSTUP_HOME:-}" ]; then
  if [ -d /usr/local/rustup ]; then
    export RUSTUP_HOME=/usr/local/rustup
  elif [ -n "${HOME:-}" ] && [ -d "$HOME/.rustup" ]; then
    export RUSTUP_HOME="$HOME/.rustup"
  fi
fi
if [ -n "${HOME:-}" ]; then
  export PATH="$HOME/.cargo/bin:/usr/local/cargo/bin:/usr/local/bin:$PATH"
else
  export PATH="/usr/local/cargo/bin:/usr/local/bin:$PATH"
fi
export CARGO_HOME="$CACHE_ROOT/cargo"
export CARGO_TARGET_DIR="$VENDOR/target"
export PIP_CACHE_DIR="${PIP_CACHE_DIR:-$CACHE_ROOT/pip}"
export npm_config_cache="${npm_config_cache:-$CACHE_ROOT/npm}"
mkdir -p "$CARGO_HOME" "$CARGO_TARGET_DIR" "$PIP_CACHE_DIR" "$npm_config_cache"

# Pinned so ripgrep lint and tests do not follow the host stable toolchain.
# Cargo newer than 1.85 places integration-test binaries where ripgrep 14.1.1
# cannot find ../rg, and host clippy drift changes which lints fail.
RUST_PIN="${RUST_PIN:-1.85.0}"

sha="-"
if command -v git >/dev/null 2>&1 && [ -d "$ROOT/.git" ]; then
  sha=$(git -C "$ROOT" rev-parse HEAD)
elif [ -n "${BENCH_SHA:-}" ]; then
  sha=$BENCH_SHA
elif [ -f "$ROOT/.bench/sha" ]; then
  sha=$(cat "$ROOT/.bench/sha")
fi

log="$ROOT/.bench/out/${job}-${matrix}.log"
: > "$log"

run() {
  # shellcheck disable=SC2086
  "$@" >>"$log" 2>&1
}

fail() {
  echo "run-job: $*" >&2
  cat "$log" >&2 || true
  exit 1
}

hash_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    python3 -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$1"
  fi
}

normalize_wheel() {
  python3 - "$1" "$2" <<'PY'
import sys, zipfile, time
src, dst = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(src, "r") as zin, zipfile.ZipFile(dst, "w") as zout:
    for info in sorted(zin.infolist(), key=lambda i: i.filename):
        data = zin.read(info.filename)
        out = zipfile.ZipInfo(filename=info.filename, date_time=(1980, 1, 1, 0, 0, 0))
        out.compress_type = zipfile.ZIP_DEFLATED
        out.external_attr = info.external_attr
        zout.writestr(out, data)
PY
}

ensure_python() {
  venv="$VENDOR/.venv"
  # Lorx links cache: directories into the checkout. python -m venv refuses a
  # symlink path, so create the environment in the real cache directory.
  real=$venv
  if [ -L "$venv" ]; then
    real=$(readlink -f "$venv" || readlink "$venv")
  fi
  if [ ! -x "$real/bin/python" ]; then
    python3 -m venv "$real"
  fi
  venv=$real
  # Pin the Flask 3.1.2 lockfile set so the suite stays green offline-ish
  # after the first download.
  "$venv/bin/pip" install -q \
    'werkzeug==3.1.3' 'pytest==8.4.1' 'click==8.2.1' 'jinja2==3.1.6' \
    'itsdangerous==2.2.0' 'blinker==1.9.0' 'markupsafe==3.0.2' \
    python-dotenv asgiref pip wheel >>"$log" 2>&1
  "$venv/bin/pip" install -q -e "$VENDOR" >>"$log" 2>&1
}

ensure_node() {
  # A Lorx cache link is a directory; treat a populated tree as warm.
  if [ ! -d "$VENDOR/node_modules/express" ] && [ ! -x "$VENDOR/node_modules/.bin/mocha" ]; then
    # Express 5.2.1 ships no package-lock.json, so npm ci cannot install it.
    if [ -f "$VENDOR/package-lock.json" ] || [ -f "$VENDOR/npm-shrinkwrap.json" ]; then
      (cd "$VENDOR" && npm ci) >>"$log" 2>&1
    else
      (cd "$VENDOR" && npm install) >>"$log" 2>&1
    fi
  fi
}

ensure_go_env() {
  export GOCACHE="${GOCACHE:-$VENDOR/.gocache}"
  export GOMODCACHE="${GOMODCACHE:-$VENDOR/.gomodcache}"
  mkdir -p "$GOCACHE" "$GOMODCACHE"
}

ensure_rust() {
  if ! command -v rustup >/dev/null 2>&1; then
    echo "run-job: rustup is required for the pinned Rust toolchain" >&2
    exit 1
  fi
  if ! rustup toolchain list | grep -q "^${RUST_PIN}"; then
    rustup toolchain install "$RUST_PIN" --profile minimal --component rustfmt --component clippy >>"$log" 2>&1
  fi
  rustup component add rustfmt clippy --toolchain "$RUST_PIN" >>"$log" 2>&1
  # ripgrep's build.rs records `git rev-parse HEAD`. The bench checkout is a
  # different repository on every sample, so hide it and keep the artifact stable.
  export GIT_DIR="$ROOT/.bench/no-git"
  # rustc embeds absolute source and registry paths in the release binary.
  # Lorx cache links make CARGO_HOME a symlink, and rustc records the real
  # path, so remap the canonical directories as well as the checkout paths.
  vendor_real=$(CDPATH='' cd -- "$VENDOR" && pwd -P)
  cargo_real=$(CDPATH='' cd -- "$CARGO_HOME" && pwd -P)
  export RUSTFLAGS="--remap-path-prefix=${vendor_real}=/lorx-bench/vendor --remap-path-prefix=${cargo_real}=/lorx-bench/cargo --remap-path-prefix=${VENDOR}=/lorx-bench/vendor --remap-path-prefix=${CARGO_HOME}=/lorx-bench/cargo${RUSTFLAGS:+ $RUSTFLAGS}"
}

cargo_rust() {
  cargo "+${RUST_PIN}" "$@"
}

tests_passed=0
tests_failed=0
tests_skipped=0
artifact_sha256="-"
exit_code=0

set +e
case "$LANGUAGE:$phase" in
  rust:lint)
    ensure_rust
    (cd "$VENDOR" && cargo_rust fmt --all -- --check) >>"$log" 2>&1
    rc=$?
    if [ $rc -eq 0 ]; then
      # ripgrep 14.1.1 trips these two deny-by-default clippy lints on 1.83 and 1.85.
      (cd "$VENDOR" && cargo_rust clippy --workspace --locked --offline -- -A clippy::never_loop -A clippy::unused_io_amount) >>"$log" 2>&1
      rc=$?
      if [ $rc -ne 0 ]; then
        (cd "$VENDOR" && cargo_rust clippy --workspace --locked -- -A clippy::never_loop -A clippy::unused_io_amount) >>"$log" 2>&1
        rc=$?
      fi
    fi
    exit_code=$rc
    ;;
  rust:test)
    ensure_rust
    # cargo test keeps one process per test binary, so ripgrep 14.1.1's
    # per-process temp counter stays unique. A process-per-test runner starts
    # every test at $TMPDIR/rust-ignore/0, and those processes delete each
    # other's fixtures even when the job TMPDIR is already private.
    (cd "$VENDOR" && cargo_rust test --workspace --offline) >>"$log" 2>&1
    rc=$?
    if [ $rc -ne 0 ]; then
      (cd "$VENDOR" && cargo_rust test --workspace) >>"$log" 2>&1
      rc=$?
    fi
    exit_code=$rc
    ;;
  rust:build)
    ensure_rust
    (cd "$VENDOR" && cargo_rust build --release --offline) >>"$log" 2>&1
    rc=$?
    if [ $rc -ne 0 ]; then
      (cd "$VENDOR" && cargo_rust build --release) >>"$log" 2>&1
      rc=$?
    fi
    exit_code=$rc
    if [ -f "$CARGO_TARGET_DIR/release/rg" ]; then
      artifact_sha256=$(hash_file "$CARGO_TARGET_DIR/release/rg")
    fi
    ;;
  node:lint)
    ensure_node
    (cd "$VENDOR" && npm run lint) >>"$log" 2>&1
    exit_code=$?
    ;;
  node:test)
    ensure_node
    (cd "$VENDOR" && npm test) >>"$log" 2>&1
    exit_code=$?
    ;;
  node:build)
    ensure_node
    (cd "$VENDOR" && npm pack --pack-destination "$DIST") >>"$log" 2>&1
    exit_code=$?
    packed=$(ls "$DIST"/express-*.tgz 2>/dev/null | head -n 1)
    if [ -n "$packed" ]; then
      cp "$packed" "$DIST/express.tgz"
      artifact_sha256=$(hash_file "$DIST/express.tgz")
    fi
    ;;
  python:lint)
    ensure_python
    "$VENDOR/.venv/bin/python" -m compileall -q "$VENDOR/src" "$VENDOR/tests" >>"$log" 2>&1
    exit_code=$?
    ;;
  python:test)
    ensure_python
    (cd "$VENDOR" && "$VENDOR/.venv/bin/pytest" -q --tb=line) >>"$log" 2>&1
    exit_code=$?
    ;;
  python:build)
    ensure_python
    (cd "$VENDOR" && "$VENDOR/.venv/bin/pip" wheel --no-deps -w "$DIST/raw" .) >>"$log" 2>&1
    exit_code=$?
    raw=$(ls "$DIST"/raw/flask-*.whl 2>/dev/null | head -n 1)
    if [ -n "$raw" ]; then
      normalize_wheel "$raw" "$DIST/flask.whl"
      artifact_sha256=$(hash_file "$DIST/flask.whl")
    fi
    ;;
  go:lint)
    ensure_go_env
    # Walking the checkout with gofmt includes a restored module cache.
    # Those files are not this project's sources, and some upstream
    # packages are not gofmt-clean.
    # Lorx links the cache directory, which gofmt does not follow; act
    # restores a real tree, so a warm lint would otherwise fail.
    unformatted=$(
      cd "$VENDOR" && find . -type f -name '*.go' \
        ! -path './.gomodcache/*' ! -path './.gocache/*' ! -path './.git/*' \
        -exec gofmt -l {} +
    ) 2>>"$log"
    rc=$?
    if [ -n "$unformatted" ]; then
      printf '%s\n' "$unformatted" >>"$log"
      rc=1
    fi
    (cd "$VENDOR" && go vet ./...) >>"$log" 2>&1
    rc2=$?
    if [ $rc -ne 0 ]; then exit_code=$rc; else exit_code=$rc2; fi
    ;;
  go:test)
    ensure_go_env
    (cd "$VENDOR" && go test -json ./...) >>"$log" 2>&1
    exit_code=$?
    ;;
  go:build)
    ensure_go_env
    # cobra is a library with more than one package, so ./... cannot write one
    # archive. Build the root package to a single file whose hash can be compared.
    (cd "$VENDOR" && CGO_ENABLED=0 go build -trimpath -o "$DIST/cobra.a" .) >>"$log" 2>&1
    exit_code=$?
    if [ -f "$DIST/cobra.a" ]; then
      artifact_sha256=$(hash_file "$DIST/cobra.a")
    fi
    ;;
  *:sidecar)
    out=$(sh "$ROOT/sidecar/check.sh" 2>>"$log")
    exit_code=$?
    echo "$out" >>"$log"
    tests_passed=$(echo "$out" | tail -n 1)
    ;;
  *)
    echo "unknown language/phase $LANGUAGE:$phase" >&2
    exit 2
    ;;
esac
set -e

# Parse test counts from the captured log using the same rules as the harness.
if [ "$phase" = "test" ]; then
  counts=$(python3 - "$LANGUAGE" "$log" <<'PY'
import json, re, sys
language, path = sys.argv[1], sys.argv[2]
text = open(path, encoding="utf-8", errors="replace").read()
passed = failed = skipped = 0
if language == "python":
    last = None
    for m in re.finditer(r"(?:(\d+) failed, )?(\d+) passed(?:, (\d+) skipped)?", text):
        last = m
    if last:
        failed = int(last.group(1) or 0)
        passed = int(last.group(2) or 0)
        skipped = int(last.group(3) or 0)
elif language == "node":
    m = re.search(r"(\d+)\s+passing", text)
    if m: passed = int(m.group(1))
    m = re.search(r"(\d+)\s+pending", text)
    if m: skipped = int(m.group(1))
    m = re.search(r"(\d+)\s+failing", text)
    if m: failed = int(m.group(1))
elif language == "rust":
    m = re.search(r"(\d+) tests run: (\d+) passed(?:, (\d+) skipped)?(?:, (\d+) failed)?", text)
    if m:
        passed = int(m.group(2)); skipped = int(m.group(3) or 0); failed = int(m.group(4) or 0)
    else:
        for m in re.finditer(r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored", text):
            passed += int(m.group(1)); failed += int(m.group(2)); skipped += int(m.group(3))
elif language == "go":
    for line in text.splitlines():
        line=line.strip()
        if not line.startswith("{"):
            continue
        try:
            ev = json.loads(line)
        except Exception:
            continue
        if not ev.get("Test"):
            continue
        a = ev.get("Action")
        if a == "pass": passed += 1
        elif a == "fail": failed += 1
        elif a == "skip": skipped += 1
print(f"{passed} {failed} {skipped}")
PY
)
  tests_passed=$(echo "$counts" | awk '{print $1}')
  tests_failed=$(echo "$counts" | awk '{print $2}')
  tests_skipped=$(echo "$counts" | awk '{print $3}')
fi

# Replay the log so CI systems capture it.
cat "$log"

line="LORX_BENCH_VERIFY job=${job} phase=${phase} sha=${sha} exit=${exit_code} tests_passed=${tests_passed} tests_failed=${tests_failed} tests_skipped=${tests_skipped} artifact_sha256=${artifact_sha256} skipped=0"
# Copy matrix caches back to the versioned checkout paths the platform saves.
if [ "$matrix" != host ]; then
  save_matrix_cache() {
    src=$1
    dst=$2
    if [ -e "$src" ]; then
      mkdir -p "$(dirname "$dst")"
      rm -rf "$dst"
      cp -a "$src" "$dst"
    fi
  }
  case "$LANGUAGE" in
    rust)
      save_matrix_cache "$CARGO_HOME" "$CHECKOUT/.cache/cargo/$matrix"
      save_matrix_cache "$CARGO_TARGET_DIR" "$CHECKOUT/vendor/target/$matrix"
      ;;
    node)
      save_matrix_cache "$npm_config_cache" "$CHECKOUT/.cache/npm/$matrix"
      ;;
    python)
      save_matrix_cache "$PIP_CACHE_DIR" "$CHECKOUT/.cache/pip/$matrix"
      ;;
    go)
      save_matrix_cache "$VENDOR/.gocache" "$CHECKOUT/vendor/.gocache/$matrix"
      save_matrix_cache "$VENDOR/.gomodcache" "$CHECKOUT/vendor/.gomodcache/$matrix"
      ;;
  esac
fi

# Go marks module-cache directories read-only. act removes the host workspace
# after the job and fails the run if those directories cannot be unlinked.
if [ "$LANGUAGE" = go ]; then
  for dir in "$VENDOR/.gomodcache" "$CHECKOUT/vendor/.gomodcache"; do
    if [ -d "$dir" ]; then
      chmod -R u+w "$dir"
    fi
  done
fi

echo "$line"
echo "$line" > "$ROOT/.bench/out/${job}-${matrix}.verify"

if [ "$exit_code" -ne 0 ]; then
  exit "$exit_code"
fi
if [ "$phase" = "test" ] && [ "$tests_passed" -le 0 ]; then
  echo "run-job: parsed zero passed tests" >&2
  exit 1
fi
if [ "$phase" = "build" ] && [ "$artifact_sha256" = "-" ]; then
  echo "run-job: missing artifact hash" >&2
  exit 1
fi
exit 0
