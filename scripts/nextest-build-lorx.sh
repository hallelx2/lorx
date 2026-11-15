#!/usr/bin/env bash
# nextest setup script: builds the `lorx` binary that git runs as the receive hooks, once per
# test run and before any test starts, and hands its path to every test as
# LORX_TEST_HOOK_PROGRAM.
#
# Tests outside lorx-server (bit's) have no NEXTEST_BIN_EXE_lorx. Building the binary from
# inside a test counts against that test's timeout, and a cold build took longer than it.
# It goes to its own target directory, as the testkit's fallback does, so this build's feature
# resolution never replaces a binary the test build produced. nextest does not tell setup
# scripts which cargo profile the tests use, so this is always the dev profile: the hooks only
# need to be the same code, not the same optimisation level.
set -euo pipefail
root="${NEXTEST_WORKSPACE_ROOT:-$(cd "$(dirname "$0")/.." && pwd)}"
# Under the shared target when one is set (a runner machine's CARGO_TARGET_DIR, HAL-2361): one
# hook build per machine rather than one per checkout, and cleared with the rest of the target
# when the disk runs short. Still its own directory inside it, for the reason above.
target="${CARGO_TARGET_DIR:-$root/target}/debug/lorx-hook-build"
mkdir -p "$target"
# Shared, so two test runs on one machine take turns building, and each then runs its own copy:
# a later run rebuilding `lorx` must never swap the binary under an earlier run's tests. The copy
# is a hard link, which costs no space: cargo replaces `lorx` with a new file when it rebuilds,
# leaving the run's link on the old one.
exec 9>"$target/.hook-build.lock"
flock 9
"${CARGO:-cargo}" build --quiet -p lorx-server --bin lorx \
  --manifest-path "$root/Cargo.toml" --target-dir "$target"
own="$target/lorx-run-${NEXTEST_RUN_ID:-$$}"
ln -f "$target/debug/lorx" "$own" 2>/dev/null || cp -f "$target/debug/lorx" "$own"
flock -u 9
exec 9>&-
# Copies from runs over a day old go, never this run's. Age is the change time, which making
# the link sets: a hard link carries the binary's modification time, so by that clock a copy of
# a binary cargo last rebuilt two days ago was a day old the moment it was made (HAL-5786).
find "$target" -maxdepth 1 -name 'lorx-run-*' ! -path "$own" -cmin +1440 -delete 2>/dev/null || true
echo "LORX_TEST_HOOK_PROGRAM=$own" >> "$NEXTEST_ENV"
