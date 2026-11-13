#!/usr/bin/env bash
# Lorx's Postgres tests, on a throwaway Postgres in a container: what GitHub's `rust` workflow ran
# as its postgres service, for Lorx's own CI (the `postgres` job in .lorx/actions/ci.yml,
# HAL-5687). The SQLite half runs in the `test` job.
#
# The tests that read LORX_TEST_PG_URL (crates/lorx-db/tests/migrations.rs) skip without it, so
# LORX_REQUIRE_PG makes a missing database a failure here rather than a quiet pass.
set -euo pipefail

tool="${LORX_CONTAINER:-}"
if [ -z "$tool" ]; then
  for t in docker podman; do
    if command -v "$t" >/dev/null 2>&1; then tool="$t"; break; fi
  done
fi
if [ -z "$tool" ]; then
  echo "postgres-tests: no docker or podman on this runner, so there is no Postgres to test against" >&2
  exit 1
fi

name="lorx-ci-pg-$$-$RANDOM"
password="lorx-ci-$RANDOM$RANDOM"
cleanup() { "$tool" rm -f "$name" >/dev/null 2>&1 || true; }
trap cleanup EXIT

# A port of the host's choosing, on loopback only: two jobs on one machine never collide, and
# nothing outside the machine can reach it.
"$tool" run -d --name "$name" -e POSTGRES_PASSWORD="$password" -p 127.0.0.1::5432 \
  postgres:17-alpine >/dev/null
port="$("$tool" port "$name" 5432/tcp | head -n1 | sed 's/.*://')"

for _ in $(seq 1 60); do
  if "$tool" exec "$name" pg_isready -U postgres -h 127.0.0.1 >/dev/null 2>&1; then
    ready=1
    break
  fi
  sleep 1
done
if [ "${ready:-0}" != 1 ]; then
  echo "postgres-tests: Postgres did not become ready in 60 s" >&2
  "$tool" logs "$name" >&2 || true
  exit 1
fi

export LORX_TEST_PG_URL="postgres://postgres:${password}@127.0.0.1:${port}/postgres"
export LORX_REQUIRE_PG=1
cargo nextest run -p lorx-db --no-fail-fast
