#!/bin/sh
# Regenerates schema.d.ts from the server's committed OpenAPI document.
#   sh scripts/generate.sh           write schema.d.ts
#   sh scripts/generate.sh --check   fail if schema.d.ts is stale (CI)
# The server side has its own drift check: UPDATE_OPENAPI=1 cargo test -p lorx-server --test openapi
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
spec="$here/../../crates/lorx-server/openapi.json"
out="$here/schema.d.ts"
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
# The generator and its whole dependency tree are locked in packages/api/bun.lock, so every
# machine and CI generate byte-identical output.
(cd "$here" && bun install --frozen-lockfile >/dev/null)
"$here/node_modules/.bin/openapi-typescript" "$spec" --output "$tmp" --alphabetize >/dev/null
{
  printf '// Generated from crates/lorx-server/openapi.json by packages/api/scripts/generate.sh. Do not edit.\n'
  cat "$tmp"
} > "$tmp.full"
if [ "${1:-}" = "--check" ]; then
  if ! cmp -s "$tmp.full" "$out"; then
    echo "packages/api/schema.d.ts is out of date. Run: cd packages/api && bun run generate" >&2
    rm -f "$tmp.full"
    exit 1
  fi
  rm -f "$tmp.full"
  echo "schema.d.ts is current"
else
  mv "$tmp.full" "$out"
  echo "wrote $out"
fi
