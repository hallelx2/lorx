#!/bin/sh
# Reproducible end-to-end benchmarks for Lorx: queue-to-first-log, local `bit run`,
# log streaming, and hosted `/mcp` round-trips. See docs/BENCHMARKS.md.
#
# Local (default): builds `lorx` and `bit`, starts an ephemeral server and runner,
# measures, and tears every child down.
# Remote: pass --url and --token (and --repo owner/name). A runner must already be
# taking jobs on that server.

set -eu

ROOT=$(CDPATH='' cd -- "$(dirname "$0")/.." && pwd)
URL=""
TOKEN=""
REPO=""
QUICK=0
SAMPLES=""
LOG_LINES=""
JSON_OUT=""
MD_OUT=""
SKIP_BUILD=0
PROFILE="release"

usage() {
  cat <<'EOF'
Usage: scripts/bench-e2e.sh [options]

  --url URL          Measure an already-running Lorx server (requires --token and --repo)
  --token TOKEN      Bearer token for --url
  --repo OWNER/NAME  Repository on the remote server
  --quick            Fewer samples and a shorter log (smoke / CI)
  --samples N        Timed samples after warmup (default: 20, or 5 with --quick)
  --log-lines N      Lines printed by the log-throughput job (default: 50000, or 8000 with --quick)
  --json PATH        Write the JSON report here (default: target/bench-e2e.json)
  --markdown PATH    Write the Markdown table here (default: target/bench-e2e.md)
  --skip-build       Use already-built binaries under target/
  --debug            Build and run debug binaries instead of release
  -h, --help         Show this help
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --url)
      URL=${2-}
      shift 2
      ;;
    --token)
      TOKEN=${2-}
      shift 2
      ;;
    --repo)
      REPO=${2-}
      shift 2
      ;;
    --quick)
      QUICK=1
      shift
      ;;
    --samples)
      SAMPLES=${2-}
      shift 2
      ;;
    --log-lines)
      LOG_LINES=${2-}
      shift 2
      ;;
    --json)
      JSON_OUT=${2-}
      shift 2
      ;;
    --markdown)
      MD_OUT=${2-}
      shift 2
      ;;
    --skip-build)
      SKIP_BUILD=1
      shift
      ;;
    --debug)
      PROFILE="debug"
      shift
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      echo "unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [ "$QUICK" -eq 1 ]; then
  [ -n "$SAMPLES" ] || SAMPLES=5
  [ -n "$LOG_LINES" ] || LOG_LINES=8000
else
  [ -n "$SAMPLES" ] || SAMPLES=20
  [ -n "$LOG_LINES" ] || LOG_LINES=50000
fi

[ -n "$JSON_OUT" ] || JSON_OUT="$ROOT/target/bench-e2e.json"
[ -n "$MD_OUT" ] || MD_OUT="$ROOT/target/bench-e2e.md"

WORKDIR=$(mktemp -d "${TMPDIR:-/tmp}/lorx-bench-e2e.XXXXXX")
CHILD_PIDS=""

cleanup() {
  status=$?
  trap - EXIT INT TERM HUP
  for pid in $CHILD_PIDS; do
    if kill -0 "$pid" 2>/dev/null; then
      kill "$pid" 2>/dev/null || true
    fi
  done
  # Give children a moment, then force-stop anything still running.
  sleep 0.2
  for pid in $CHILD_PIDS; do
    if kill -0 "$pid" 2>/dev/null; then
      kill -9 "$pid" 2>/dev/null || true
    fi
    wait "$pid" 2>/dev/null || true
  done
  rm -rf "$WORKDIR"
  exit "$status"
}

trap cleanup EXIT INT TERM HUP

need() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "bench-e2e.sh: $1 is required" >&2
    exit 1
  fi
}

need git
need python3
need cargo

# The server creates repositories with `git init --ref-format` (git 2.45+) and the
# testkit requires 2.54. An older git makes POST /repos fail with an unrelated 500.
git_ver=$(git --version | awk '{print $3}')
git_major=${git_ver%%.*}
git_rest=${git_ver#*.}
git_minor=${git_rest%%.*}
if [ "$git_major" -lt 2 ] || { [ "$git_major" -eq 2 ] && [ "$git_minor" -lt 54 ]; }; then
  echo "bench-e2e.sh: git $git_ver is older than 2.54, which Lorx needs" >&2
  exit 1
fi

if [ -n "$URL" ]; then
  if [ -z "$TOKEN" ] || [ -z "$REPO" ]; then
    echo "bench-e2e.sh: --url requires --token and --repo owner/name" >&2
    exit 2
  fi
fi

BIN_DIR="$ROOT/target/$PROFILE"
LORX_BIN="$BIN_DIR/lorx"
BIT_BIN="$BIN_DIR/bit"

if [ "$SKIP_BUILD" -eq 0 ]; then
  if [ "$PROFILE" = "release" ]; then
    cargo build --release -p lorx-server --bin lorx -p bit --bin bit --manifest-path "$ROOT/Cargo.toml"
  else
    cargo build -p lorx-server --bin lorx -p bit --bin bit --manifest-path "$ROOT/Cargo.toml"
  fi
fi

if [ ! -x "$BIT_BIN" ]; then
  echo "bench-e2e.sh: missing $BIT_BIN (build bit first)" >&2
  exit 1
fi

free_port() {
  python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()'
}

start_child() {
  # Record the pid so cleanup can stop it. The child is started in this shell.
  CHILD_PIDS="$CHILD_PIDS $!"
}

if [ -z "$URL" ]; then
  if [ ! -x "$LORX_BIN" ]; then
    echo "bench-e2e.sh: missing $LORX_BIN (build lorx-server first)" >&2
    exit 1
  fi
  PORT=$(free_port)
  URL="http://127.0.0.1:$PORT"
  DATA="$WORKDIR/data"
  mkdir -p "$DATA"
  SERVER_LOG="$WORKDIR/server.log"
  # Isolated data dir, JSON logs so the sign-up code can be read, breach check off
  # so the local harness does not depend on an outbound password-list lookup.
  LORX_AUTH__BREACH_CHECK=false \
  LORX_LOG__FORMAT=json \
  LORX_LOG__FILTER=info \
  LORX_REQUEST_TIMEOUT_MS=300000 \
    "$LORX_BIN" serve --data "$DATA" --listen "127.0.0.1:$PORT" \
    >"$SERVER_LOG" 2>&1 &
  start_child

  USERNAME="bench$(echo $$ | tr -cd '0-9' | tail -c 6)"
  # Usernames are 1-39 letters, digits or hyphens.
  USERNAME=$(printf '%s' "$USERNAME" | tr -cd 'a-z0-9')
  [ -n "$USERNAME" ] || USERNAME="bench$$"
  PASSWORD="a sensible passphrase"

  export LORX_BENCH_SERVER_LOG="$SERVER_LOG"
  python3 "$ROOT/scripts/bench_e2e.py" setup-local \
    --url "$URL" \
    --server-log "$SERVER_LOG" \
    --state "$WORKDIR/state.json" \
    --username "$USERNAME" \
    --password "$PASSWORD" \
    --repo-name bench

  RUNNER_TOKEN=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["runner_token"])' "$WORKDIR/state.json")
  export HOME="$WORKDIR/home"
  export XDG_CONFIG_HOME="$WORKDIR/config"
  export XDG_DATA_HOME="$WORKDIR/xdg-data"
  export XDG_CACHE_HOME="$WORKDIR/cache"
  export LORX_RUNNER_CONFIG="$WORKDIR/runner.json"
  export LORX_RUNNER_DATA="$WORKDIR/runner-data"
  mkdir -p "$HOME" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$LORX_RUNNER_DATA"
  "$BIT_BIN" runner register "$URL" --token "$RUNNER_TOKEN" --name bench-runner
  "$BIT_BIN" runner run >"$WORKDIR/runner.log" 2>&1 &
  start_child
  PUSH=1
else
  python3 "$ROOT/scripts/bench_e2e.py" write-remote-state \
    --url "$URL" \
    --token "$TOKEN" \
    --repo "$REPO" \
    --state "$WORKDIR/state.json"
  PUSH=0
fi

mkdir -p "$(dirname "$JSON_OUT")" "$(dirname "$MD_OUT")" "$WORKDIR/measure"

set -- measure \
  --state "$WORKDIR/state.json" \
  --work "$WORKDIR/measure" \
  --bit "$BIT_BIN" \
  --samples "$SAMPLES" \
  --warmup 1 \
  --log-lines "$LOG_LINES" \
  --json "$JSON_OUT" \
  --markdown "$MD_OUT"
if [ "${PUSH:-0}" -eq 1 ]; then
  set -- "$@" --push
fi

python3 "$ROOT/scripts/bench_e2e.py" "$@"

echo "JSON report: $JSON_OUT"
echo "Markdown report: $MD_OUT"
