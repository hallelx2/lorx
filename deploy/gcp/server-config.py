#!/usr/bin/env python3
"""Writes the VM's lorx.toml (HAL-1544) to stdout: the mailbox from ~/.config/lorx/mail.env,
anything else carried over from the laptop's lorx.toml (GitHub and Google sign-in), and what the VM needs
for the rest. deploy.sh pipes it straight onto the VM, so the mail password never lands in a
file of its own, a log or a terminal.

    deploy/gcp/server-config.py [--ssh] [laptop lorx.toml]
    deploy/gcp/server-config.py --runner-machines

`--ssh` serves git over SSH on port 22, once the admin sshd has moved off it. `--runner-machines`
lists the runner pools' machines instead.
"""

import sys
import tomllib
from pathlib import Path

HOST = "git.lorx.space"
WEB = "https://lorx.space"
MAIL_ENV = Path.home() / ".config/lorx/mail.env"

# Cloud runner machines the server starts when hallelx2's jobs wait (HAL-1707): each stops itself
# after 15 idle minutes, so it costs only its disk until then. Made with deploy/gcp/runner/create.sh.
RUNNER_POOLS = [
    {
        "name": "hallelx2-cloud",
        "owner": "hallelx2",
        "labels": ["linux", "x64"],
        "start_after_secs": 20,
        # A first boot installs the toolchain and registers the machine (HAL-1714, HAL-1736): a
        # boot that has not taken a job within 10 minutes is judged to have failed.
        "boot_secs": 600,
        "gce": {
            # vectorless-prod, beside the server's mbprep-selfhosted (HAL-5708): c2d-standard-8 and
            # c2d-standard-4 on Debian 13. lorx-runner-1 (e2-standard-2) is retired.
            "project": "vectorless-prod",
            "zone": "europe-west1-b",
            "instances": ["lorx-runner-2", "lorx-runner-3"],
        },
    }
]

# `--runner-machines`: the pools' machines, one "project zone instance" a line, for deploy.sh to
# bring each one's startup script up to date. Reads no secrets.
if "--runner-machines" in sys.argv[1:]:
    for pool in RUNNER_POOLS:
        gce = pool["gce"]
        for instance in gce["instances"]:
            print(gce["project"], gce["zone"], instance)
    sys.exit(0)

args = [a for a in sys.argv[1:] if a != "--ssh"]
ssh = "--ssh" in sys.argv[1:]
source = Path(args[0] if args else Path.home() / ".config/lorx/lorx.toml")
laptop = tomllib.loads(source.read_text())

config = {
    "listen": "127.0.0.1:4040",
    "data_dir": "/var/lib/lorx/data",
    # Clone URLs, `bit auth login`, and links the server makes.
    "public_url": f"https://{HOST}",
    "web_url": WEB,
    "auth": {
        # Caddy sends exactly one X-Forwarded-For entry: see deploy/gcp/Caddyfile.
        "proxy_hops": 1,
    },
}
if ssh:
    config["ssh"] = {"listen": "0.0.0.0:22", "public_host": HOST}
mail = dict(
    line.split("=", 1)
    for line in MAIL_ENV.read_text().splitlines()
    if "=" in line and not line.lstrip().startswith("#")
)
for key in ("LORX_MAIL_ADDRESS", "LORX_MAIL_PASSWORD", "LORX_MAIL_SMTP_HOST", "LORX_MAIL_SMTP_PORT"):
    if not mail.get(key):
        sys.exit(f"{MAIL_ENV} has no {key}")
config["mail"] = {
    "provider": "smtp",
    "from": f"Lorx <{mail['LORX_MAIL_ADDRESS']}>",
    "smtp": {
        "host": mail["LORX_MAIL_SMTP_HOST"],
        "port": int(mail["LORX_MAIL_SMTP_PORT"]),
        "username": mail["LORX_MAIL_ADDRESS"],
        "password": mail["LORX_MAIL_PASSWORD"],
    },
}
if "github" in laptop:
    config["github"] = laptop["github"]
if "google" in laptop:
    config["google"] = laptop["google"]
config["runner_pools"] = RUNNER_POOLS

def value(v):
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, int):
        return str(v)
    if isinstance(v, str):
        return '"' + v.replace("\\", "\\\\").replace('"', '\\"') + '"'
    if isinstance(v, list):
        return "[" + ", ".join(value(x) for x in v) + "]"
    raise TypeError(f"cannot write {type(v).__name__}")


def tables(v):
    return isinstance(v, list) and v and all(isinstance(x, dict) for x in v)


def emit(table, prefix=""):
    lines = [
        f"{k} = {value(v)}"
        for k, v in table.items()
        if not isinstance(v, dict) and not tables(v)
    ]
    for k, v in table.items():
        name = f"{prefix}.{k}" if prefix else k
        if isinstance(v, dict):
            lines += ["", f"[{name}]"] + emit(v, name)
        elif tables(v):
            for item in v:
                lines += ["", f"[[{name}]]"] + emit(item, name)
    return lines


print("# Written by deploy/gcp/server-config.py (HAL-1544). Redeploying rewrites it.")
print("\n".join(emit(config)))
