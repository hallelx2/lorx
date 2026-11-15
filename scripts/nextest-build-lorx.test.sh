#!/usr/bin/env bash
# Checks scripts/nextest-build-lorx.sh without building anything: `cargo` is a stub.
#
# HAL-5786: the run's copy of `lorx` is a hard link, so it carries the binary's modification
# time. When the binary was over a day old and cargo had nothing to rebuild, the clean-up of
# day-old copies deleted the copy the script had just made, and every test that starts a server
# through the hook program failed with "No such file or directory".
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fail() { echo "FAIL: $1" >&2; exit 1; }

export CARGO_TARGET_DIR="$work/target"
export CARGO="$work/cargo"
export NEXTEST_WORKSPACE_ROOT="$work"
build="$CARGO_TARGET_DIR/debug/lorx-hook-build"
mkdir -p "$build/debug"

# A cargo with nothing to rebuild: it leaves the two-day-old binary as it is.
printf '#!/bin/sh\nexit 0\n' > "$CARGO"
chmod +x "$CARGO"
echo "old build" > "$build/debug/lorx"
touch -d '2 days ago' "$build/debug/lorx"

export NEXTEST_RUN_ID=first
export NEXTEST_ENV="$work/env-first"
"$here/nextest-build-lorx.sh"
own="$(sed -n 's/^LORX_TEST_HOOK_PROGRAM=//p' "$NEXTEST_ENV")"
[ "$own" = "$build/lorx-run-first" ] || fail "the run was told $own"
[ -f "$own" ] || fail "the run's own copy of a day-old binary was deleted"
[ "$(cat "$own")" = "old build" ] || fail "the run's copy is not the binary"

# A second run on the same machine keeps the first run's copy: its tests may still be going.
export NEXTEST_RUN_ID=second
export NEXTEST_ENV="$work/env-second"
"$here/nextest-build-lorx.sh"
[ -f "$build/lorx-run-second" ] || fail "the second run's copy is missing"
[ -f "$build/lorx-run-first" ] || fail "a second run deleted the first run's copy"

echo "ok: nextest-build-lorx.sh keeps a run's copy of a day-old binary"
