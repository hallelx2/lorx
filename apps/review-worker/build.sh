#!/usr/bin/env bash
# The Worker's build command (wrangler.toml runs it): worker-build, with the C compiler pointed
# at tree-sitter's wasm headers (see crates/lorx-review/build-wasm.sh for why).
set -euo pipefail
cd "$(dirname "$0")"

manifest=$(cargo metadata --format-version 1 --filter-platform wasm32-unknown-unknown \
  | grep -o '"manifest_path":"[^"]*/tree-sitter-language-[^"]*/Cargo.toml"' \
  | head -n 1 | sed 's/"manifest_path":"//; s/"$//')
[ -n "$manifest" ] || { echo "tree-sitter-language not found in cargo metadata" >&2; exit 1; }
export CC_wasm32_unknown_unknown="${CC_wasm32_unknown_unknown:-clang}"
export CFLAGS_wasm32_unknown_unknown="-I$(dirname "$manifest")/wasm/include ${CFLAGS_wasm32_unknown_unknown:-}"
export PATH="$HOME/.cargo/bin:$PATH"
command -v worker-build >/dev/null || { echo "install it: cargo install worker-build --locked" >&2; exit 1; }
exec worker-build --release
