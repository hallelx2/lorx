#!/usr/bin/env bash
# Deploys lorx serve to the VM (HAL-1544), from this checkout.
#
#   deploy/gcp/deploy.sh --setup          # first time: prepare the host (host-setup.sh)
#   deploy/gcp/deploy.sh --migrate-data   # once: copy the laptop's data (stop it there first)
#   deploy/gcp/deploy.sh                  # build, then install the binary, config and units, and
#                                         # the runner machines' startup script
#   deploy/gcp/deploy.sh --release-22     # once the rest works: git over SSH takes port 22
#
# The binary is built in a Debian 13 container (the laptop's glibc is newer than the VM's).
# Secrets go from ~/.config/lorx (the mailbox in mail.env, the relay key in relay.env) straight
# onto the VM over SSH: never an argument, a log line or a file in the repository.
# GitHub App CI, and GitHub and Google sign-in when this laptop has none, are kept from the VM's own
# lorx.toml, merged there so those secrets never leave it. A deploy that would drop any other
# setting the VM runs with stops before it installs anything.
set -euo pipefail

PROJECT="${LORX_GCP_PROJECT:-mbprep-selfhosted}"
ZONE="${LORX_GCP_ZONE:-europe-west1-b}"
VM="${LORX_GCP_VM:-lorx-1}"
REPO="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$REPO/deploy/gcp"
CONF="$HOME/.config/lorx"
# The git the server and the runner machines run, pinned (HAL-2254): not whatever git the machine
# deploying happens to have. Raise it here, deploy, and both move.
GIT_VERSION="${GIT_VERSION:-$(tr -d '[:space:]' < "$HERE/GIT_VERSION")}"
fail() { echo "deploy: $*" >&2; exit 1; }

# The admin sshd listens on 2222 once host-setup.sh has run, on 22 before.
PORT=
vm() {
  local attempt
  if [ -z "$PORT" ]; then
    local round p
    for round in 1 2 3 4; do
      for p in 2222 22; do
        if gcloud compute ssh "$VM" --project "$PROJECT" --zone "$ZONE" --tunnel-through-iap \
          --ssh-flag="-p $p" --ssh-flag="-o ConnectTimeout=20" --command true \
          </dev/null >/dev/null 2>&1; then
          PORT=$p
          break 2
        fi
      done
      sleep $((round * 5))
    done
    [ -n "$PORT" ] || fail "cannot reach $VM over IAP"
  fi
  # Retried: the connection to Google's APIs from here drops now and then. A command fed on
  # stdin (put) is tried once, since a failed attempt may have eaten its input.
  if [ "${VM_STDIN:-}" = 1 ]; then
    gcloud compute ssh "$VM" --project "$PROJECT" --zone "$ZONE" --tunnel-through-iap \
      --ssh-flag="-p $PORT" --ssh-flag="-o ConnectTimeout=20" --command "$1"
    return
  fi
  local tries=4
  [ "${VM_ONCE:-}" = 1 ] && tries=1
  for attempt in $(seq 1 $tries); do
    local rc=0
    gcloud compute ssh "$VM" --project "$PROJECT" --zone "$ZONE" --tunnel-through-iap \
      --ssh-flag="-p $PORT" --ssh-flag="-o ConnectTimeout=20" --command "$1" </dev/null || rc=$?
    [ $rc -eq 0 ] && return 0
    # gcloud crashing on a dropped connection exits 1, like a failing command, so any failure
    # is retried: every command sent here is safe to run twice.
    sleep $((attempt * 5))
  done
  return $rc
}
# put <local file> <remote path>: through stdin, so nothing lands on the VM world-readable.
put() { VM_STDIN=1 vm "sudo install -m ${3:-0644} /dev/stdin $2 && sudo test -s $2" < "$1"; }

# Stages /etc/lorx/lorx.toml.new from this checkout, keeping what the running config has that this
# laptop doesn't (server-config.py --keep-running). The merge runs on the VM with --in-place, so
# the VM's secrets are never copied here or printed. With no running config, the generated file
# stays as it is.
install_lorx_config() {
  local ssh_flag="${1:-}"
  # Not local: the exit trap removes it however the deploy ends, since it holds the secrets.
  cfg=$(mktemp)
  trap 'rm -f "$cfg"' EXIT
  chmod 600 "$cfg"
  python3 "$HERE/server-config.py" $ssh_flag "$CONF/lorx.toml" > "$cfg" \
    || fail "server-config.py failed; nothing was installed"
  grep -q '^public_url = ' "$cfg" || fail "the generated config is incomplete; nothing was installed"
  put "$cfg" /etc/lorx/lorx.toml.new 0640
  rm -f "$cfg"
  vm "command -v python3 >/dev/null" \
    || fail "python3 is required on $VM to keep the running config's settings"
  put "$HERE/server-config.py" /tmp/lorx-server-config.py 0700
  vm "sudo python3 /tmp/lorx-server-config.py --in-place --keep-running /etc/lorx/lorx.toml /etc/lorx/lorx.toml.new \
    && sudo chown root:lorx /etc/lorx/lorx.toml.new && sudo chmod 0640 /etc/lorx/lorx.toml.new" \
    || fail "could not keep the running config's settings; nothing was installed"
  # On its own: vm retries a dropped connection, and the merge needs the script still there.
  vm "sudo rm -f /tmp/lorx-server-config.py /etc/lorx/lorx.toml.new.merge"
}

case "${1:-}" in
  --setup)
    put "$HERE/host-setup.sh" /tmp/host-setup.sh 0700
    put "$HERE/build-git.sh" /tmp/build-git.sh 0700
    vm "sudo GIT_VERSION=$GIT_VERSION bash /tmp/host-setup.sh"
    exit 0
    ;;
  --release-22)
    # Port 22 is opened to everyone only now, when it becomes git's: before, it was the admin
    # sshd's, and only IAP could reach it.
    for attempt in 1 2 3 4; do
      gcloud compute firewall-rules describe lorx-git-ssh --project "$PROJECT" --format="value(name)" >/dev/null 2>&1 && break
      gcloud compute firewall-rules create lorx-git-ssh --project "$PROJECT" --quiet --network default \
        --direction INGRESS --allow tcp:22 --target-tags lorx --source-ranges 0.0.0.0/0 && break
      sleep $((attempt * 5))
    done
    put "$HERE/host-setup.sh" /tmp/host-setup.sh 0700
    put "$HERE/build-git.sh" /tmp/build-git.sh 0700
    PORT=2222
    vm "sudo GIT_VERSION=$GIT_VERSION bash /tmp/host-setup.sh --release-22 && sudo touch /etc/lorx/ssh-on-22"
    [ -f "$CONF/lorx.toml" ] || fail "no $CONF/lorx.toml to carry settings over from"
    [ -f "$CONF/mail.env" ] || fail "no $CONF/mail.env with the mailbox to send from"
    install_lorx_config --ssh
    vm "if sudo test -f /etc/lorx/lorx.toml.new; then sudo mv /etc/lorx/lorx.toml.new /etc/lorx/lorx.toml; fi \
      && sudo systemctl restart lorx && sleep 3 && sudo ss -ltnp 'sport = :22'"
    exit 0
    ;;
  --migrate-data)
    src="$HOME/.local/share/lorx"
    [ -f "$src/lorx.db" ] || fail "no laptop data at $src"
    if pgrep -u "$USER" -x lorx >/dev/null; then fail "stop lorx serve on the laptop first"; fi
    # Only into an empty data directory: extracting over a database would leave the VM's own
    # write-ahead log to be replayed onto the laptop's database.
    vm "sudo test -z \"\$(sudo ls -A /var/lib/lorx/data)\"" \
      || fail "the VM already has data in /var/lib/lorx/data; move it aside first"
    vm "sudo systemctl stop lorx 2>/dev/null || true"
    # Everything but scratch space and sockets, owned by lorx on the VM.
    tar -C "$src" --exclude=./tmp --exclude=./run -czf - . \
      | VM_STDIN=1 vm "sudo tar -C /var/lib/lorx/data -xzf - && sudo chown -R lorx:lorx /var/lib/lorx/data && sudo chmod 0750 /var/lib/lorx/data"
    # Started again if it is installed; a first deploy starts it on the copied data.
    vm "if systemctl cat lorx >/dev/null 2>&1; then sudo systemctl start lorx; fi"
    exit 0
    ;;
  "") ;;
  *) fail "unknown option $1" ;;
esac

[ -f "$CONF/lorx.toml" ] || fail "no $CONF/lorx.toml to carry settings over from"
[ -f "$CONF/mail.env" ] || fail "no $CONF/mail.env with the mailbox to send from"
[ -f "$CONF/relay.env" ] || fail "no $CONF/relay.env to take the relay key from"
grep -Eq '^LORX_RELAY_KEY=[A-Za-z0-9_-]{32,}$' "$CONF/relay.env" \
  || fail "relay.env must hold LORX_RELAY_KEY, 32+ characters of [A-Za-z0-9_-]"

BIN="${LORX_BIN:-}"
if [ -z "$BIN" ]; then
  echo "building lorx for Debian 13..."
  mkdir -p "$HOME/.cache/lorx-trixie-cargo"
  docker run --rm -u "$(id -u):$(id -g)" -e CARGO_HOME=/cargo \
    -v "$HOME/.cache/lorx-trixie-cargo:/cargo" -v "$REPO:/src" -w /src \
    -e CARGO_TARGET_DIR=/src/target/trixie rust:1-trixie \
    cargo build --release --locked -p lorx-server --bin lorx
  BIN="$REPO/target/trixie/release/lorx"
fi
[ -x "$BIN" ] || fail "no binary at $BIN"

echo "installing on $VM..."
vm true  # works out the admin port
for attempt in 1 2 3 4 5; do
  gcloud compute scp "$BIN" "$VM:/tmp/lorx.new" --project "$PROJECT" --zone "$ZONE" \
    --tunnel-through-iap --port "$PORT" --compress >/dev/null && break
  [ "$attempt" -lt 5 ] || fail "could not copy the binary to $VM"
  sleep $((attempt * 5))
done

# The config is made here and checked before it can replace the running one: a generator that
# fails writes nothing, rather than an empty lorx.toml the next restart would come up on.
# Git over SSH only once --release-22 has freed port 22.
# (With sudo: /etc/lorx is readable by root and lorx only, and a check that cannot see the
# marker would quietly drop git over SSH from the config.)
SSH_FLAG=$(vm "sudo test -f /etc/lorx/ssh-on-22 && echo --ssh || true")
[ -n "$SSH_FLAG" ] || [ "${LORX_NO_SSH_YET:-}" = 1 ] || vm "! sudo test -d /etc/lorx || ! sudo ss -ltnp 'sport = :22' | grep -q lorx" \
  || fail "lorx serves git over SSH on 22 but no marker says so; refusing to drop it"
install_lorx_config $SSH_FLAG
put "$CONF/relay.env" /etc/caddy/lorx.env 0600
# The Caddyfile is checked as it will run (with the key) before it replaces the running one.
put "$HERE/Caddyfile" /etc/caddy/Caddyfile.new 0644
vm "sudo caddy validate --config /etc/caddy/Caddyfile.new --adapter caddyfile --envfile /etc/caddy/lorx.env >/dev/null 2>&1 \
  || { echo 'the new Caddyfile does not validate; the running one stays' >&2; exit 1; }"
# Each runner pool machine boots with the startup script in its metadata, which create.sh set
# once: bring it up to date, or a machine keeps booting with whatever it was made with. With it,
# the git build and the version production runs, so the runners test against the server's git
# (HAL-2156). Before the restart, since the new server may start a machine as soon as it is up.
# add-metadata keeps every other key, the registration token lorx-server may have written included.
python3 "$HERE/server-config.py" --runner-machines | while read -r project zone machine; do
  for attempt in 1 2 3 4; do
    gcloud compute instances add-metadata "$machine" --project "$project" --zone "$zone" \
      --metadata-from-file startup-script="$HERE/runner/startup.sh",lorx-build-git="$HERE/build-git.sh" \
      --metadata lorx-git-version="$GIT_VERSION" >/dev/null && break
    [ "$attempt" -lt 4 ] || fail "could not update $machine's startup script"
    sleep $((attempt * 5))
  done
done
put "$HERE/lorx.service" /etc/systemd/system/lorx.service 0644
vm "sudo mkdir -p /etc/systemd/system/caddy.service.d"
put "$HERE/caddy-override.conf" /etc/systemd/system/caddy.service.d/lorx.conf 0644

# Each of these is safe to run again after a dropped connection: the swaps happen only while
# their staged file is still there. The checks run with sudo: /etc/lorx is readable by root and
# lorx only, and a plain [ -f ] there is always false (the new config was never installed).
vm "sudo chown root:lorx /etc/lorx/lorx.toml.new 2>/dev/null; \
  if sudo test -f /etc/lorx/lorx.toml.new; then sudo mv /etc/lorx/lorx.toml.new /etc/lorx/lorx.toml; fi; \
  if [ -f /etc/caddy/Caddyfile.new ]; then sudo mv /etc/caddy/Caddyfile.new /etc/caddy/Caddyfile; fi; \
  if [ -f /tmp/lorx.new ]; then sudo install -m 0755 /tmp/lorx.new /usr/local/bin/lorx && rm -f /tmp/lorx.new; fi"
vm "sudo systemctl daemon-reload && sudo systemctl enable lorx caddy >/dev/null 2>&1 \
  && sudo systemctl restart lorx && sudo systemctl restart caddy"

# Up only when it answers: one minute, waited for on the VM itself.
# The config that runs is the one just made: a swap that silently didn't happen stops here.
vm "sudo test ! -e /etc/lorx/lorx.toml.new" || fail "the new lorx.toml was not installed"
if VM_ONCE=1 vm "for i in \$(seq 1 30); do curl -fsS -o /dev/null http://127.0.0.1:4040/api/v1/health && exit 0; sleep 2; done; exit 1"; then
  echo "lorx serve is up on $VM"
  exit 0
fi
vm "sudo journalctl -u lorx -n 40 --no-pager" || true
fail "lorx serve did not answer within 60 s"
