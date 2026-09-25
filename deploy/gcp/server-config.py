#!/usr/bin/env python3
"""Writes the VM's lorx.toml (HAL-1544) to stdout, from the laptop's config for what is secret
(mail) and from what the VM needs for the rest. deploy.sh pipes it straight onto the VM, so
the mail password never lands in a file of its own, a log or a terminal.

    deploy/gcp/server-config.py [--ssh] [laptop lorx.toml]

`--ssh` serves git over SSH on port 22, once the admin sshd has moved off it.
"""

import sys
import tomllib
from pathlib import Path

HOST = "git.lorx.hallelx2.com"

args = [a for a in sys.argv[1:] if a != "--ssh"]
ssh = "--ssh" in sys.argv[1:]
source = Path(args[0] if args else Path.home() / ".config/lorx/lorx.toml")
laptop = tomllib.loads(source.read_text())

config = {
    "listen": "127.0.0.1:4040",
    "data_dir": "/var/lib/lorx/data",
    # Clone URLs, `bit auth login`, and links the server makes.
    "public_url": f"https://{HOST}",
    "web_url": laptop.get("web_url", "https://lorx.hallelx2.com"),
    "auth": {
        # Caddy sends exactly one X-Forwarded-For entry: see deploy/gcp/Caddyfile.
        "proxy_hops": 1,
    },
}
if ssh:
    config["ssh"] = {"listen": "0.0.0.0:22", "public_host": HOST}
if "mail" in laptop:
    config["mail"] = laptop["mail"]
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
