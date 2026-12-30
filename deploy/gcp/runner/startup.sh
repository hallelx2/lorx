#!/bin/bash
# A Lorx cloud runner machine's startup script (HAL-1707), run by GCE on every boot.
#
# - Installs what a runner needs (Docker, git, bit) and the toolchain Lorx-hosted jobs expect on
#   the machine (HAL-1736): Rust with clippy, rustfmt and the wasm32 target, cargo-nextest,
#   clang, bun and Node. Every install is skipped once done, so only the first boot is slow;
#   bit upgrades itself on boot.
# - Registers itself (HAL-1714): lorx-server writes a one-time registration token into this
#   machine's metadata before it first starts it, and this redeems it. Nobody registers Lorx's
#   own machines by hand. The token is read from the metadata server and handed to bit on
#   stdin, never on a command line or in a log; the server removes it once it is spent.
# - Runs the runner's service, which powers the machine off after 15 idle minutes.
set -eu

RUNNER_HOME=/home/runner
as_runner() { su - runner -c "$1"; }
meta() {
  curl -fsS -H 'Metadata-Flavor: Google' \
    "http://metadata.google.internal/computeMetadata/v1/instance/attributes/$1" 2>/dev/null || true
}

if ! id runner >/dev/null 2>&1; then
  apt-get update -qq
  apt-get install -y -qq git curl ca-certificates docker.io build-essential pkg-config unzip nodejs npm >/dev/null
  useradd --create-home --shell /bin/bash --groups docker runner
fi
# Machines made before HAL-1736 have the runner user but not the build tools.
if ! command -v cc >/dev/null 2>&1 || ! command -v node >/dev/null 2>&1; then
  apt-get update -qq
  apt-get install -y -qq build-essential pkg-config unzip nodejs npm >/dev/null
fi

# git at the version production runs, built from source (HAL-2156): Lorx's own tests need what the
# server needs (`git replay --ref --ref-action`, 2.54+), and Debian 13 has 2.47.
# deploy.sh and create.sh put the build script and the version in the metadata; /usr/local/bin is
# first on the runner's PATH. Built once per version.
git_version=$(meta lorx-git-version)
if [ -n "$git_version" ] && [ "$(/usr/local/bin/git --version 2>/dev/null)" != "git version $git_version" ]; then
  meta lorx-build-git > /root/build-git.sh
  if ! [ -s /root/build-git.sh ] || ! bash /root/build-git.sh "$git_version" \
    || [ "$(/usr/local/bin/git --version 2>/dev/null)" != "git version $git_version" ]; then
    # Debian's git can't run what Lorx's tests need: taking jobs would fail every one. Serve
    # nothing and power off; lorx-server leaves a machine that booted without taking work alone
    # for a while (5 minutes, doubling to 6 hours), so a lasting failure doesn't rebuild often.
    echo "Building git $git_version failed: this machine takes no jobs, and powers off." >&2
    systemctl disable --now lorx-runner.service 2>/dev/null || true
    shutdown -h +1 "lorx-runner: git $git_version could not be built"
    exit 1
  fi
fi

if [ ! -x "$RUNNER_HOME/.local/bin/bit" ]; then
  as_runner 'curl -fsSL https://bit.lorx.space/install.sh | sh'
else
  as_runner "$RUNNER_HOME/.local/bin/bit upgrade" || true
fi

# The toolchain, as the runner user (jobs run as it).
if [ ! -x "$RUNNER_HOME/.cargo/bin/cargo" ]; then
  as_runner 'curl -fsSL https://sh.rustup.rs | sh -s -- -y --no-modify-path --profile minimal --component clippy,rustfmt'
fi
# The review engine's core is also built for Cloudflare Workers (ci.yml's review-wasm): its C
# grammars need clang, whose WebAssembly backend Debian's build has, and Rust's wasm32 std
# (HAL-2142).
if ! command -v clang >/dev/null 2>&1; then
  apt-get update -qq
  apt-get install -y -qq clang lld >/dev/null
fi
if ! as_runner "$RUNNER_HOME/.cargo/bin/rustup target list --installed" | grep -qx wasm32-unknown-unknown; then
  as_runner "$RUNNER_HOME/.cargo/bin/rustup target add wasm32-unknown-unknown"
fi
if [ ! -x "$RUNNER_HOME/.cargo/bin/cargo-nextest" ]; then
  as_runner 'curl -fsSL https://get.nexte.st/latest/linux | tar zxf - -C ~/.cargo/bin'
fi
if [ ! -x "$RUNNER_HOME/.bun/bin/bun" ]; then
  as_runner 'curl -fsSL https://bun.sh/install | bash' >/dev/null
fi

# Register with the token lorx-server put in the metadata. A token there is always the newest
# one: the server writes one only for a machine it has no runner for (it was never registered, or
# its runner was deleted), so it is redeemed even over an existing registration, which bit replaces.
# A token already spent (a reboot before the server removed it) is refused and changes nothing.
host=$(meta lorx-host)
labels=$(meta lorx-runner-labels)
token=$(meta lorx-registration-token)
if [ -n "$token" ] && [ -n "$host" ]; then
  name=$(hostname -s)
  labels_arg=""
  if [ -n "$labels" ]; then labels_arg="--labels $labels"; fi
  if printf %s "$token" | su - runner -c \
    "LORX_RUNNER_TOKEN=\$(cat) $RUNNER_HOME/.local/bin/bit runner register $host --name $name $labels_arg"; then
    echo "Registered as the Lorx runner $name with $host."
  else
    echo "Registering as a Lorx runner failed; the next start brings a new token." >&2
  fi
fi
unset token

cat > /etc/systemd/system/lorx-runner.service <<'UNIT'
# A cloud runner machine's runner (HAL-1707). It takes jobs until 15 minutes pass with none, then
# the machine powers off, so it costs only its disk until Lorx starts it again for waiting work.
# Stopping the service by hand leaves the machine on: only an idle stop leaves the mark below.
[Unit]
Description=Lorx runner (bit runner run)
Wants=network-online.target
After=network-online.target docker.service
# A runner that keeps failing (removed on the server, a broken upgrade) never idles out: after
# four failed starts in 15 minutes, give up and power off rather than bill for nothing.
StartLimitIntervalSec=15min
StartLimitBurst=4
OnFailure=poweroff.target

[Service]
User=runner
Environment=LORX_RUNNER_DATA=/home/runner/.local/share/lorx-runner
# The toolchain installed above, for the jobs this runner starts (HAL-1736).
Environment=PATH=/home/runner/.cargo/bin:/home/runner/.bun/bin:/home/runner/.local/bin:/usr/local/bin:/usr/bin:/bin
# One cargo target directory for every job, so a job reuses what the last one built instead of
# compiling the workspace from nothing; no debug info and no incremental state keep it small.
Environment=CARGO_TARGET_DIR=/home/runner/.cache/lorx-ci/target
Environment=CARGO_PROFILE_DEV_DEBUG=0
Environment=CARGO_PROFILE_TEST_DEBUG=0
Environment=CARGO_INCREMENTAL=0
# Registered and starting: the power-off first boot scheduled for an unregistered machine is off.
ExecStartPre=+-/sbin/shutdown -c
# A shared target directory must not fill the disk: past 80% it is cleared, and rebuilt.
ExecStartPre=/bin/sh -c 'u=$(df --output=pcent /home | tail -1 | tr -dc 0-9); if [ "$u" -gt 80 ]; then rm -rf /home/runner/.cache/lorx-ci/target; fi'
# The newest bit before taking jobs. The service is enabled, so it starts at boot alongside this
# script, before the script's own upgrade: an upgrade there replaced the file but not the running
# runner, and every boot's first jobs ran on the previous release (measured 2026-10-06: run 30's
# review job ran at 11:03:15 on 0.1.5; the script upgraded to 0.1.6 at 11:03:20). Offline or
# failing, the runner starts on the bit it has.
ExecStartPre=-/home/runner/.local/bin/bit upgrade
ExecStart=/home/runner/.local/bin/bit runner run --idle-exit 15m
Restart=on-failure
RestartSec=15
# SIGTERM lets the job in hand finish.
TimeoutStopSec=30min
ExecStopPost=+/bin/sh -c 'm=/home/runner/.local/share/lorx-runner/idle-exited; if [ -f "$m" ]; then rm -f "$m"; systemctl poweroff; fi'

[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload
# Start only once registered: an unregistered runner would fail and restart for nothing. A
# machine with no registration and no token (its first boot from create.sh, before lorx-server has
# seeded it) powers off in five minutes, so the pool can hand it a token and start it again.
if [ -f "$RUNNER_HOME/.config/lorx-runner/runner.json" ]; then
  systemctl enable --now lorx-runner.service
else
  shutdown -h +5 "Not registered as a Lorx runner: powering off in five minutes."
fi
