#!/bin/sh
# Deterministic real-build fixture: checksum the pinned payload and verify it.
# Uses only POSIX tools so the same script runs on Lorx, act, Woodpecker and GitHub Actions
# without a network fetch or a language toolchain.
set -eu

ROOT=$(CDPATH='' cd -- "$(dirname "$0")" && pwd)
PAYLOAD="$ROOT/payload.txt"
EXPECT="$ROOT/payload.cksum"
ARTIFACT="$ROOT/artifact.txt"

if [ ! -f "$PAYLOAD" ] || [ ! -f "$EXPECT" ]; then
  echo "real-build: missing payload or checksum" >&2
  exit 1
fi

got=$(cksum "$PAYLOAD" | awk '{print $1 " " $2}')
want=$(cat "$EXPECT")
if [ "$got" != "$want" ]; then
  echo "real-build: checksum mismatch: got '$got' want '$want'" >&2
  exit 1
fi

# "Build": write a pinned artifact derived only from the payload bytes.
{
  echo "lorx-compare-artifact-v1"
  echo "$got"
  cat "$PAYLOAD"
} >"$ARTIFACT"

# "Test": the artifact must round-trip the checksum line.
artifact_sum=$(sed -n '2p' "$ARTIFACT")
if [ "$artifact_sum" != "$want" ]; then
  echo "real-build: artifact checksum mismatch" >&2
  exit 1
fi

echo "real-build ok $got"
