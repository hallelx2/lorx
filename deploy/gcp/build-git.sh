#!/usr/bin/env bash
# Builds git from its release tarball into /usr/local, at the version given, checked against
# kernel.org's signed checksums. Run as root, idempotently: nothing happens when that version is
# already there.
#
#   build-git.sh 2.55.0
#
# Used by both kinds of Lorx machine, so they run the git production runs: the server host
# (host-setup.sh), because the server needs a recent `git replay` and Debian's is older; and the
# runner machines (runner/startup.sh, which gets this script from its metadata), because Lorx's own
# tests need what the server needs (`git replay --ref --ref-action`, git 2.54+, HAL-2156).
set -euo pipefail

GIT_VERSION="${1:?usage: build-git.sh VERSION (e.g. 2.55.0)}"
if [ "$(/usr/local/bin/git --version 2>/dev/null)" = "git version $GIT_VERSION" ]; then
  exit 0
fi

export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get install -y -q --no-install-recommends \
  ca-certificates curl gnupg gpg xz-utils make gcc libc6-dev zlib1g-dev libssl-dev \
  libcurl4-openssl-dev libexpat1-dev libpcre2-dev gettext >/dev/null

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
base="https://mirrors.edge.kernel.org/pub/software/scm/git"
curl -fsSL -o "$work/git.tar.xz" "$base/git-$GIT_VERSION.tar.xz"
curl -fsSL -o "$work/sha256sums.asc" "$base/sha256sums.asc"
# The checksums are signed by kernel.org's checksum autosigner. Its key comes from kernel.org's
# key repository and must have the pinned fingerprint (measured 2026-09-25), and only the signed
# text is trusted: a mirror that swapped the tarball and the list together fails here.
export GNUPGHOME="$work/gnupg"
install -d -m 0700 "$GNUPGHOME"
curl -fsSL -o "$work/autosigner.asc" \
  https://git.kernel.org/pub/scm/docs/kernel/pgpkeys.git/plain/keys/632D3A06589DA6B1.asc
gpg -q --import "$work/autosigner.asc"
gpg --with-colons --list-keys | grep -qx 'fpr:::::::::B8868C80BA62A1FFFAF5FDA9632D3A06589DA6B1:' \
  || { echo "the kernel.org autosigner key does not have the pinned fingerprint" >&2; exit 1; }
gpg -q --batch --output "$work/sha256sums" --decrypt "$work/sha256sums.asc" 2>/dev/null \
  || { echo "sha256sums.asc is not signed by the kernel.org autosigner" >&2; exit 1; }
unset GNUPGHOME
want=$(awk -v f="git-$GIT_VERSION.tar.xz" '$2 == f { print $1 }' "$work/sha256sums")
[ -n "$want" ] || { echo "no signed checksum for git-$GIT_VERSION" >&2; exit 1; }
echo "$want  $work/git.tar.xz" | sha256sum -c --quiet
tar -C "$work" -xJf "$work/git.tar.xz"
make -C "$work/git-$GIT_VERSION" -j"$(nproc)" prefix=/usr/local NO_TCLTK=1 NO_PERL=1 NO_RUST=1 \
  NO_PYTHON=1 INSTALL_SYMLINKS=1 all >/dev/null
make -C "$work/git-$GIT_VERSION" prefix=/usr/local NO_TCLTK=1 NO_PERL=1 NO_PYTHON=1 NO_RUST=1 \
  INSTALL_SYMLINKS=1 install >/dev/null
/usr/local/bin/git --version
