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
target="$root/target/debug/lorx-hook-build"
"${CARGO:-cargo}" build --quiet -p lorx-server --bin lorx \
  --manifest-path "$root/Cargo.toml" --target-dir "$target"
echo "LORX_TEST_HOOK_PROGRAM=$target/debug/lorx" >> "$NEXTEST_ENV"
