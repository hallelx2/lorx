#!/usr/bin/env bash
# Prepares the Lorx VM (HAL-1544). Runs on the VM as root, idempotently; deploy/gcp/deploy.sh
# copies it up and runs it. It:
#   - formats (once) and mounts the data disk at /var/lib/lorx;
#   - builds git from source at GIT_VERSION (without its optional Rust parts), since the server
#     needs a recent `git replay` and Debian's is older;
#   - installs Caddy from its own repository;
#   - creates the `lorx` user, and moves the admin sshd to port 2222 so git over SSH can have 22.
set -euo pipefail

GIT_VERSION="${GIT_VERSION:?set GIT_VERSION, e.g. 2.55.0}"
DATA=/var/lib/lorx

export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get install -y -q --no-install-recommends \
  ca-certificates curl gnupg gpg xz-utils make gcc libc6-dev zlib1g-dev libssl-dev \
  libcurl4-openssl-dev libexpat1-dev libpcre2-dev gettext sqlite3 debian-keyring \
  debian-archive-keyring apt-transport-https

# The data disk: formatted only if it has no filesystem, mounted by UUID.
DEV=/dev/disk/by-id/google-lorx-data
if ! blkid "$DEV" >/dev/null 2>&1; then
  mkfs.ext4 -q -m 0 -L lorx-data -E lazy_itable_init=0,lazy_journal_init=0,discard "$DEV"
fi
UUID=$(blkid -s UUID -o value "$DEV")
mkdir -p "$DATA"
grep -q "$UUID" /etc/fstab || echo "UUID=$UUID $DATA ext4 discard,defaults,nofail 0 2" >> /etc/fstab
mountpoint -q "$DATA" || mount "$DATA"

id lorx >/dev/null 2>&1 || useradd --system --home-dir "$DATA" --shell /usr/sbin/nologin lorx
install -d -o lorx -g lorx -m 0750 "$DATA/data"
install -d -o root -g lorx -m 0750 /etc/lorx

# git, from the release tarball, checked against kernel.org's published checksum.
if [ "$(/usr/local/bin/git --version 2>/dev/null)" != "git version $GIT_VERSION" ]; then
  work=$(mktemp -d)
  base="https://mirrors.edge.kernel.org/pub/software/scm/git"
  curl -fsSL -o "$work/git.tar.xz" "$base/git-$GIT_VERSION.tar.xz"
  curl -fsSL -o "$work/sha256sums.asc" "$base/sha256sums.asc"
  # The checksums are signed by kernel.org's checksum autosigner. Its key comes from
  # kernel.org's key repository and must have the pinned fingerprint (measured 2026-09-25), and
  # only the signed text is trusted: a mirror that swapped the tarball and the list together
  # fails here.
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
  rm -rf "$work"
fi
/usr/local/bin/git --version

# Caddy, from its own signed repository.
if ! command -v caddy >/dev/null; then
  curl -fsSL https://dl.cloudsmith.io/public/caddy/stable/gpg.key \
    | gpg --dearmor --yes -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
  curl -fsSL https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt \
    > /etc/apt/sources.list.d/caddy-stable.list
  apt-get update -q
  apt-get install -y -q caddy
fi

# The admin sshd on 2222 (the firewall lets only IAP reach it). 22 stays too until
# deploy.sh has checked 2222 works; then `--release-22` hands 22 to git over SSH.
cat > /etc/ssh/sshd_config.d/10-lorx-admin.conf <<'CONF'
# Lorx (HAL-1544): the admin sshd. Port 22 belongs to git over SSH (lorx serve).
Port 2222
CONF
# Once released (the marker deploy.sh leaves), a setup run again keeps 22 for git.
if [ "${1:-}" != "--release-22" ] && [ ! -f /etc/lorx/ssh-on-22 ]; then
  echo "Port 22" >> /etc/ssh/sshd_config.d/10-lorx-admin.conf
fi
sshd -t
systemctl reload ssh || systemctl restart ssh
echo "host ready"
