#!/bin/sh
# Realistic multi-language CI benchmark. See docs/BENCHMARKS.md.
# Single entrypoint for a fresh Debian 13 VM.

set -eu

ROOT=$(CDPATH='' cd -- "$(dirname "$0")/.." && pwd)
PATH="/usr/local/bin:/usr/local/cargo/bin:${HOME}/.cargo/bin:${PATH}"
export PATH
export PYTHONUNBUFFERED=1

if ! command -v python3 >/dev/null 2>&1; then
  echo "bench-realistic.sh: python3 is required" >&2
  exit 1
fi

if [ "${1:-}" = "--provision" ]; then
  shift
  exec python3 "$ROOT/scripts/bench_realistic.py" --provision "$@"
fi

exec python3 "$ROOT/scripts/bench_realistic.py" "$@"
