#!/bin/sh
# Tiny second package for the monorepo / partial-change shape.
set -eu
root=$(CDPATH='' cd -- "$(dirname "$0")" && pwd)
test -f "$root/VERSION"
# Three trivial assertions so the verifier sees a non-zero test count.
n=0
grep -q '^sidecar ' "$root/VERSION"
n=$((n + 1))
test -s "$root/check.sh"
n=$((n + 1))
test -d "$root"
n=$((n + 1))
echo "sidecar tests: $n passed"
echo "$n"
