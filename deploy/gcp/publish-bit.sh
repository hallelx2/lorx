#!/usr/bin/env bash
# Publishes a bit release (HAL-1585) to https://git.lorx.space/dl/bit, where the one-line
# installers download from.
#
#   deploy/gcp/publish-bit.sh bit-v0.1.0            # the GitHub release release-bit.yml made
#   deploy/gcp/publish-bit.sh --dir dist 0.1.0      # archives and SHA256SUMS built elsewhere
#
# Every archive is checked against SHA256SUMS here, copied to the VM, checked again there, and
# only then does `latest` move to it. A version already published is never overwritten: its
# archives are cached as immutable by anyone who fetched them.
set -euo pipefail

PROJECT="${LORX_GCP_PROJECT:-mbprep-selfhosted}"
ZONE="${LORX_GCP_ZONE:-europe-west1-b}"
VM="${LORX_GCP_VM:-lorx-1}"
GH_REPO="${LORX_GH_REPO:-hallelx2/lorx}"
ROOT=/var/lib/lorx-dl/bit
fail() { echo "publish-bit: $*" >&2; exit 1; }

if [ "${1:-}" = --dir ]; then
  SRC="${2:?--dir needs a directory}"
  VERSION="${3:?and a version}"
else
  TAG="${1:?usage: publish-bit.sh bit-v<version> | --dir <dir> <version>}"
  VERSION="${TAG#bit-v}"
  SRC="$(mktemp -d)"
  trap 'rm -rf "$SRC"' EXIT
  gh release download "$TAG" -R "$GH_REPO" -D "$SRC" || fail "could not download the release $TAG"
fi
VERSION="${VERSION#v}"
[[ "$VERSION" =~ ^[0-9A-Za-z.+-]+$ ]] || fail "\"$VERSION\" is not a version"
[ -f "$SRC/SHA256SUMS" ] || fail "no SHA256SUMS in $SRC"
(cd "$SRC" && sha256sum --check --strict SHA256SUMS) || fail "the archives do not match SHA256SUMS"
mapfile -t FILES < <(awk '{ sub(/^\*/, "", $2); print $2 }' "$SRC/SHA256SUMS")
for f in "${FILES[@]}"; do
  [[ "$f" == "bit-$VERSION-"* ]] || fail "$f is not an archive of bit $VERSION"
done

# The admin sshd: 2222 once host-setup.sh has run.
PORT="${LORX_GCP_SSH_PORT:-2222}"
vm() {
  local attempt rc=0
  for attempt in 1 2 3 4; do
    rc=0
    gcloud compute ssh "$VM" --project "$PROJECT" --zone "$ZONE" --tunnel-through-iap \
      --ssh-flag="-p $PORT" --ssh-flag="-o ConnectTimeout=20" --command "$1" </dev/null || rc=$?
    [ $rc -eq 0 ] && return 0
    sleep $((attempt * 5))
  done
  return $rc
}

STAGE="/tmp/bit-$VERSION.$$"
# An answer, not an exit status: a dropped connection must not read as "already published".
state="$(vm "if sudo test -e $ROOT/v$VERSION; then echo published; else echo free; fi" | tail -n 1)" \
  || fail "could not reach $VM to check whether bit $VERSION is published"
case "$state" in
  free) ;;
  published) fail "bit $VERSION is already published; bump the version" ;;
  *) fail "could not tell whether bit $VERSION is published (got \"$state\")" ;;
esac
vm "rm -rf $STAGE && mkdir -p $STAGE"
for f in SHA256SUMS "${FILES[@]}"; do
  for attempt in 1 2 3 4 5; do
    gcloud compute scp "$SRC/$f" "$VM:$STAGE/$f" --project "$PROJECT" --zone "$ZONE" \
      --tunnel-through-iap --port "$PORT" >/dev/null && break
    [ "$attempt" -lt 5 ] || fail "could not copy $f to $VM"
    sleep $((attempt * 5))
  done
done
# Checked again where it will be served; then the directory appears whole, and `latest` moves
# last (written aside and renamed, so a download never sees half a version number).
vm "cd $STAGE && sha256sum --check --strict --quiet SHA256SUMS \
  && sudo mkdir -p $ROOT && sudo chmod 0755 /var/lib/lorx-dl $ROOT \
  && sudo chmod 0644 $STAGE/* && sudo chmod 0755 $STAGE \
  && sudo chown -R root:root $STAGE && sudo mv $STAGE $ROOT/v$VERSION \
  && printf '%s\n' '$VERSION' | sudo tee $ROOT/.latest.new >/dev/null \
  && sudo mv $ROOT/.latest.new $ROOT/latest"

# As a downloader sees it.
got="$(curl -fsS "https://git.lorx.space/dl/bit/latest")" || fail "https://git.lorx.space/dl/bit/latest does not answer"
[ "$got" = "$VERSION" ] || fail "latest says $got, not $VERSION"
curl -fsS "https://git.lorx.space/dl/bit/v$VERSION/SHA256SUMS" | diff -q - "$SRC/SHA256SUMS" >/dev/null \
  || fail "the published SHA256SUMS differs from the release's"
echo "bit $VERSION is published: curl -fsSL https://bit.lorx.space/install.sh | sh"
