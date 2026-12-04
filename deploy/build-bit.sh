#!/usr/bin/env bash
# Builds bit's release archives for every platform the installers serve, on this machine, in
# Docker: the same six targets, names and SHA256SUMS as .github/workflows/release-bit.yml, for
# when GitHub Actions cannot run (HAL-1595).
#
#   deploy/build-bit.sh [out-dir]          # default: dist/bit-<version>
#   deploy/gcp/publish-bit.sh --dir dist/bit-<version> <version>
#
# Linux (static musl) and macOS come from cargo-zigbuild's image, which carries the macOS SDK;
# Windows (MSVC) from cargo-xwin's, which fetches Microsoft's CRT and SDK headers. The Linux
# builds are then run, as a check that they start: in Alpine (musl only) and Debian.
set -euo pipefail

REPO="$(cd "$(dirname "$0")/.." && pwd)"
fail() { echo "build-bit: $*" >&2; exit 1; }
command -v docker >/dev/null || fail "needs docker"

VERSION="$(cd "$REPO" && cargo metadata --no-deps --format-version 1 \
  | python3 -c 'import json,sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "bit"))')"
OUT="${1:-$REPO/dist/bit-$VERSION}"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
rm -f "$OUT"/bit-"$VERSION"-* "$OUT/SHA256SUMS"

# AGPL-3.0: every archive carries the licence and says where its exact source is.
NOTICE="$(mktemp -d)"
trap 'rm -rf "$NOTICE"' EXIT
cp "$REPO/LICENSE" "$NOTICE/LICENSE"
"$REPO/deploy/bit-source-notice.sh" "$VERSION" > "$NOTICE/SOURCE.txt"

ZIG_IMAGE="${BIT_ZIG_IMAGE:-ghcr.io/rust-cross/cargo-zigbuild:latest}"
XWIN_IMAGE="${BIT_XWIN_IMAGE:-messense/cargo-xwin:latest}"
CACHE="$HOME/.cache/lorx-bit-release"
mkdir -p "$CACHE/cargo" "$CACHE/xwin"

# Each image as the user that owns the checkout, so nothing it writes is root's; the registry is
# cached between runs.
run() {
  local image=$1
  shift
  docker run --rm -u "$(id -u):$(id -g)" -e HOME=/tmp -e CARGO_HOME=/cargo \
    -v "$CACHE/cargo:/cargo" -v "$CACHE/xwin:/xwin" -e XWIN_CACHE_DIR=/xwin \
    -v "$REPO:/src" -w /src "$image" "$@"
}

ZIG_TARGETS=(x86_64-unknown-linux-musl aarch64-unknown-linux-musl x86_64-apple-darwin aarch64-apple-darwin)
WIN_TARGETS=(x86_64-pc-windows-msvc aarch64-pc-windows-msvc)

for t in "${ZIG_TARGETS[@]}"; do
  echo "building $t..."
  run "$ZIG_IMAGE" sh -c "rustup target list --installed | grep -qx $t || rustup target add $t; \
    CARGO_TARGET_DIR=/src/target/release-zig cargo zigbuild --release --locked -p bit --target $t" \
    || fail "$t did not build"
  bin="$REPO/target/release-zig/$t/release/bit"
  [ -f "$bin" ] || fail "no binary for $t"
  tar -czf "$OUT/bit-$VERSION-$t.tar.gz" -C "$(dirname "$bin")" bit -C "$NOTICE" LICENSE SOURCE.txt
done
for t in "${WIN_TARGETS[@]}"; do
  echo "building $t..."
  # The xwin image's own rustc lags (1.89 in October 2026, while tree-sitter needs 1.90), so
  # build with current stable, installed in the container. rustup installs it with the image's
  # own CARGO_HOME (it fails writing its proxies into the mounted /cargo), and the toolchain's
  # bin goes first on PATH so cargo and rustc are stable's own, not rustup's proxies.
  run "$XWIN_IMAGE" sh -c "CARGO_HOME=/usr/local/cargo rustup toolchain install stable --profile minimal --target $t >/dev/null && \
    PATH=\"\$(dirname \"\$(rustup which --toolchain stable rustc)\"):\$PATH\" \
    CARGO_TARGET_DIR=/src/target/release-xwin cargo xwin build --release --locked -p bit --target $t" \
    || fail "$t did not build"
  exe="$REPO/target/release-xwin/$t/release/bit.exe"
  [ -f "$exe" ] || fail "no binary for $t"
  python3 - "$exe" "$OUT/bit-$VERSION-$t.zip" "$NOTICE" <<'PY'
import sys, zipfile
with zipfile.ZipFile(sys.argv[2], "w", zipfile.ZIP_DEFLATED) as z:
    z.write(sys.argv[1], "bit.exe")
    z.write(sys.argv[3] + "/LICENSE", "LICENSE")
    z.write(sys.argv[3] + "/SOURCE.txt", "SOURCE.txt")
PY
done

# The Linux builds start and report this version, on a musl-only system and a glibc one.
for image in alpine:3 debian:stable-slim; do
  got="$(docker run --rm --platform linux/amd64 -v "$OUT:/d:ro" "$image" sh -c \
    "tar -xzf /d/bit-$VERSION-x86_64-unknown-linux-musl.tar.gz -C /tmp && /tmp/bit --version")" \
    || fail "the x86_64 Linux build does not run on $image"
  [[ "$got" == *"$VERSION"* ]] || fail "the build on $image says \"$got\""
  echo "runs on $image: $got"
done
file_type() { file -b "$1" | cut -d, -f1-2; }
if command -v file >/dev/null; then
  tmp="$(mktemp -d)"
  for t in "${ZIG_TARGETS[@]}"; do
    tar -xzf "$OUT/bit-$VERSION-$t.tar.gz" -C "$tmp" && echo "$t: $(file_type "$tmp/bit")"
  done
  rm -rf "$tmp"
fi

(cd "$OUT" && sha256sum bit-"$VERSION"-* > SHA256SUMS && cat SHA256SUMS)
echo "built bit $VERSION in $OUT"
