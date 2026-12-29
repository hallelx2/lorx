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
VENDOR="$ROOT/vendor"
DIST="$ROOT/dist"
LANG_FILE="$ROOT/.bench/language"
LANGUAGE=$(cat "$LANG_FILE")
mkdir -p "$DIST" "$ROOT/.bench/out" "$ROOT/.cache"

# Idiomatic dependency caches live inside the checkout so Lorx can keep them
# with cache: and the other platforms can restore the same paths.
export CARGO_HOME="${CARGO_HOME:-$ROOT/.cache/cargo}"
export PIP_CACHE_DIR="${PIP_CACHE_DIR:-$ROOT/.cache/pip}"
export npm_config_cache="${npm_config_cache:-$ROOT/.cache/npm}"
mkdir -p "$CARGO_HOME" "$PIP_CACHE_DIR" "$npm_config_cache"

sha="-"
if command -v git >/dev/null 2>&1 && [ -d "$ROOT/.git" ]; then
  sha=$(git -C "$ROOT" rev-parse HEAD)
elif [ -n "${BENCH_SHA:-}" ]; then
  sha=$BENCH_SHA
elif [ -f "$ROOT/.bench/sha" ]; then
  sha=$(cat "$ROOT/.bench/sha")
fi

log="$ROOT/.bench/out/${job}.log"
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
    (cd "$VENDOR" && npm ci) >>"$log" 2>&1
  fi
}

ensure_go_env() {
  export GOCACHE="${GOCACHE:-$VENDOR/.gocache}"
  export GOMODCACHE="${GOMODCACHE:-$VENDOR/.gomodcache}"
  mkdir -p "$GOCACHE" "$GOMODCACHE"
}

tests_passed=0
tests_failed=0
tests_skipped=0
artifact_sha256="-"
exit_code=0

set +e
case "$LANGUAGE:$phase" in
  rust:lint)
    (cd "$VENDOR" && cargo check --workspace --offline) >>"$log" 2>&1
    if [ $? -ne 0 ]; then
      (cd "$VENDOR" && cargo check --workspace) >>"$log" 2>&1
    fi
    exit_code=$?
    ;;
  rust:test)
    if command -v cargo-nextest >/dev/null 2>&1 || cargo nextest --version >/dev/null 2>&1; then
      (cd "$VENDOR" && cargo nextest run --workspace --offline) >>"$log" 2>&1
      rc=$?
      if [ $rc -ne 0 ]; then
        (cd "$VENDOR" && cargo nextest run --workspace) >>"$log" 2>&1
        rc=$?
      fi
    else
      (cd "$VENDOR" && cargo test --workspace --offline) >>"$log" 2>&1
      rc=$?
      if [ $rc -ne 0 ]; then
        (cd "$VENDOR" && cargo test --workspace) >>"$log" 2>&1
        rc=$?
      fi
    fi
    exit_code=$rc
    ;;
  rust:build)
    (cd "$VENDOR" && cargo build --release --offline) >>"$log" 2>&1
    rc=$?
    if [ $rc -ne 0 ]; then
      (cd "$VENDOR" && cargo build --release) >>"$log" 2>&1
      rc=$?
    fi
    exit_code=$rc
    if [ -f "$VENDOR/target/release/rg" ]; then
      artifact_sha256=$(hash_file "$VENDOR/target/release/rg")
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
    (cd "$VENDOR" && test -z "$(gofmt -l .)") >>"$log" 2>&1
    rc=$?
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
    (cd "$VENDOR" && CGO_ENABLED=0 go build -trimpath -o "$DIST/cobra.a" ./...) >>"$log" 2>&1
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
echo "$line"
echo "$line" > "$ROOT/.bench/out/${job}.verify"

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
