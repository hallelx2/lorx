#!/bin/bash
# A Lorx cloud runner machine's startup script (HAL-1707), run by GCE on every boot: Docker, git,
# bit and the runner's service. Installs are skipped once done; bit upgrades itself on boot.
# Registering is separate, once, as the runner user:  bit runner register --token lorx_rr_…
set -eu
if ! id runner >/dev/null 2>&1; then
  apt-get update -qq
  apt-get install -y -qq git curl ca-certificates docker.io >/dev/null
  useradd --create-home --shell /bin/bash --groups docker runner
fi
if [ ! -x /home/runner/.local/bin/bit ]; then
  su - runner -c 'curl -fsSL https://lorx.space/install.sh | sh'
else
  su - runner -c '/home/runner/.local/bin/bit upgrade' || true
fi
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
# Registered and starting: the power-off first boot scheduled for an unregistered machine is off.
ExecStartPre=+-/sbin/shutdown -c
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
# Start only once registered: an unregistered runner would fail and restart for nothing. An
# unregistered machine powers off within the hour, so a skipped registration costs an hour.
if [ -f /home/runner/.config/lorx-runner/runner.json ]; then
  systemctl enable --now lorx-runner.service
else
  shutdown -h +60 "Not registered as a Lorx runner: powering off in an hour."
fi
