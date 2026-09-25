#!/usr/bin/env python3
"""Writes the VM's lorx.toml (HAL-1544) to stdout: the mailbox from ~/.config/lorx/mail.env,
anything else carried over from the laptop's lorx.toml (GitHub sign-in), and what the VM needs
for the rest. deploy.sh pipes it straight onto the VM, so the mail password never lands in a
file of its own, a log or a terminal.

    deploy/gcp/server-config.py [--ssh] [laptop lorx.toml]

`--ssh` serves git over SSH on port 22, once the admin sshd has moved off it.
"""

import sys
import tomllib
from pathlib import Path

HOST = "git.lorx.space"
WEB = "https://lorx.space"
MAIL_ENV = Path.home() / ".config/lorx/mail.env"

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


def emit(table, prefix=""):
    lines = [f"{k} = {value(v)}" for k, v in table.items() if not isinstance(v, dict)]
    for k, v in table.items():
        if isinstance(v, dict):
            name = f"{prefix}.{k}" if prefix else k
            lines += ["", f"[{name}]"] + emit(v, name)
    return lines


print("# Written by deploy/gcp/server-config.py (HAL-1544). Redeploying rewrites it.")
print("\n".join(emit(config)))
