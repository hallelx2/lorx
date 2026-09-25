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
# An operationId used by more than one operation (the server names them after its handler
# functions: `list`, `get`, `create`, ...) makes openapi-typescript key them all to one entry of
# `operations`, so every path but one gets another path's types. Such ids are dropped here and
# those operations are typed inline under their paths. Unique ids are kept as they are.
unique="$tmp.spec.json"
bun -e '
const fs = require("fs");
const spec = JSON.parse(fs.readFileSync(process.argv[1], "utf8"));
const seen = {};
const ops = Object.values(spec.paths).flatMap((item) => Object.values(item).filter((o) => o && typeof o === "object" && "responses" in o));
for (const o of ops) if (o.operationId) seen[o.operationId] = (seen[o.operationId] ?? 0) + 1;
for (const o of ops) if (o.operationId && seen[o.operationId] > 1) delete o.operationId;
fs.writeFileSync(process.argv[2], JSON.stringify(spec));
' "$spec" "$unique"
"$here/node_modules/.bin/openapi-typescript" "$unique" --output "$tmp" --alphabetize >/dev/null
rm -f "$unique"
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
