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
  libcurl4-openssl-dev libexpat1-dev libpcre2-dev gettext sqlite3 python3 debian-keyring \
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

# git, from the release tarball, checked against kernel.org's signed checksums (shared with the
# runner machines, which run the same version).
bash "$(dirname "$0")/build-git.sh" "$GIT_VERSION"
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
