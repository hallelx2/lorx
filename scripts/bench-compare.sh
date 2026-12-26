#!/bin/sh
# Head-to-head CI comparison harness. See docs/BENCHMARKS.md.
# Thin wrapper around scripts/bench_compare.py (Python 3 stdlib only).

set -eu

ROOT=$(CDPATH='' cd -- "$(dirname "$0")/.." && pwd)

if ! command -v python3 >/dev/null 2>&1; then
  echo "bench-compare.sh: python3 is required" >&2
  exit 1
fi

exec python3 "$ROOT/scripts/bench_compare.py" "$@"
