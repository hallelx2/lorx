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
# openapi-typescript keys `operations` by operationId, so two operations sharing one would type
# one with the other's request and answer. The server gives each its own (`{module}_{handler}`,
# checked by its openapi test); refuse a document that doesn't rather than type it wrong.
bun -e '
const spec = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"));
const seen = {};
for (const [path, item] of Object.entries(spec.paths))
  for (const [method, o] of Object.entries(item)) {
    if (!o || typeof o !== "object" || !("responses" in o)) continue;
    if (!o.operationId) { console.error(`${method} ${path} has no operationId`); process.exit(1); }
    if (seen[o.operationId]) { console.error(`operationId ${o.operationId} is used by both ${seen[o.operationId]} and ${method} ${path}`); process.exit(1); }
    seen[o.operationId] = `${method} ${path}`;
  }
' "$spec"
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
