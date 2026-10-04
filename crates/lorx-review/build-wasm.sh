#!/usr/bin/env bash
# Builds lorx-review for wasm32-unknown-unknown (the target Cloudflare Workers run):
#   crates/lorx-review/build-wasm.sh [--release]
#
# The tree-sitter grammars are C, and wasm32-unknown-unknown has no C library, so their
# `#include <stdlib.h>` fails. tree-sitter-language ships the headers tree-sitter needs for this
# target; this points the C compiler at them. Needs clang (with the wasm32 backend) and the
# wasm32-unknown-unknown Rust standard library.
set -euo pipefail
cd "$(dirname "$0")/../.."

manifest=$(cargo metadata --format-version 1 --filter-platform wasm32-unknown-unknown \
  | grep -o '"manifest_path":"[^"]*/tree-sitter-language-[^"]*/Cargo.toml"' \
  | head -n 1 | sed 's/"manifest_path":"//; s/"$//')
if [ -z "$manifest" ]; then
  echo "tree-sitter-language not found in cargo metadata" >&2
  exit 1
fi
headers="$(dirname "$manifest")/wasm/include"
[ -f "$headers/stdlib.h" ] || { echo "no wasm headers at $headers" >&2; exit 1; }

export CC_wasm32_unknown_unknown="${CC_wasm32_unknown_unknown:-clang}"
export CFLAGS_wasm32_unknown_unknown="-I$headers ${CFLAGS_wasm32_unknown_unknown:-}"
exec cargo build -p lorx-review --target wasm32-unknown-unknown "$@"
