#!/usr/bin/env python3
"""Writes the VM's lorx.toml (HAL-1544) to stdout: the mailbox from ~/.config/lorx/mail.env,
anything else carried over from the laptop's lorx.toml (GitHub and Google sign-in), and what the VM needs
for the rest. deploy.sh pipes it straight onto the VM, so the mail password never lands in a
file of its own, a log or a terminal.

    deploy/gcp/server-config.py [--ssh] [laptop lorx.toml]
    deploy/gcp/server-config.py --runner-machines
    deploy/gcp/server-config.py --merge-github-app EXISTING GENERATED
    deploy/gcp/server-config.py --in-place --merge-github-app EXISTING GENERATED

`--ssh` serves git over SSH on port 22, once the admin sshd has moved off it. `--runner-machines`
lists the runner pools' machines instead.

`--merge-github-app` copies a `[github_app]` table from EXISTING into GENERATED. Deploy runs that
on the VM with `--in-place`, so a hand-written GitHub App section (and its webhook secret) stays
on the server and never appears in a deploy log. A missing EXISTING, or one with no
`[github_app]`, leaves GENERATED unchanged. An incomplete `[github_app]` fails rather than
dropping GitHub App CI.
"""

import os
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


def value(v):
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, int):
        return str(v)
    if isinstance(v, Path):
        v = str(v)
    if isinstance(v, str):
        escaped = (
            v.replace("\\", "\\\\")
            .replace('"', '\\"')
            .replace("\n", "\\n")
            .replace("\r", "\\r")
            .replace("\t", "\\t")
        )
        return '"' + escaped + '"'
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


def load_toml(path):
    """Parse a TOML file. Decode errors name the path only: the file may hold secrets."""
    try:
        return tomllib.loads(Path(path).read_text())
    except FileNotFoundError:
        raise
    except OSError as e:
        sys.exit(f"{path}: {e.strerror}")
    except tomllib.TOMLDecodeError:
        sys.exit(f"{path} is not valid TOML")


def github_app_from(existing, path):
    """The `[github_app]` table to keep, or None when GitHub App CI is off."""
    if "github_app" not in existing:
        return None
    section = existing["github_app"]
    if not isinstance(section, dict):
        sys.exit(f"{path}: [github_app] is not a table")
    app_id = section.get("app_id")
    secret = section.get("webhook_secret")
    key = section.get("private_key")
    key_file = section.get("private_key_file")
    if not isinstance(app_id, str) or not app_id.strip():
        sys.exit(f"{path}: github_app.app_id is missing")
    if not isinstance(secret, str) or not secret:
        sys.exit(f"{path}: github_app.webhook_secret is missing")
    has_key = isinstance(key, str) and bool(key.strip())
    has_file = isinstance(key_file, str) and bool(str(key_file).strip())
    if not has_key and not has_file:
        sys.exit(f"{path}: github_app needs private_key or private_key_file")
    kept = {}
    for k, v in section.items():
        if v is None:
            continue
        kept[k] = v
    return kept


def merged_config(generated_text, existing_path):
    """GENERATED, plus `[github_app]` from EXISTING when that file has one."""
    generated = generated_text if generated_text.endswith("\n") else generated_text + "\n"
    existing_file = Path(existing_path)
    if not existing_file.is_file():
        return generated
    existing = load_toml(existing_file)
    section = github_app_from(existing, existing_path)
    if section is None:
        return generated
    new = load_toml_text(generated, "generated config")
    new["github_app"] = section
    header = ""
    first = generated.splitlines()[0] if generated.splitlines() else ""
    if first.startswith("#"):
        header = first + "\n"
    return header + "\n".join(emit(new)) + "\n"


def load_toml_text(text, label):
    try:
        return tomllib.loads(text)
    except tomllib.TOMLDecodeError:
        sys.exit(f"{label} is not valid TOML")


def write_in_place(path, text):
    dest = Path(path)
    tmp = dest.with_name(dest.name + ".merge")
    tmp.write_text(text)
    os.chmod(tmp, 0o640)
    os.replace(tmp, dest)


def merge_github_app(argv):
    in_place = "--in-place" in argv
    args = [a for a in argv if a not in ("--in-place", "--merge-github-app")]
    if len(args) != 2:
        sys.exit("usage: server-config.py [--in-place] --merge-github-app EXISTING GENERATED")
    existing_path, generated_path = args
    generated_file = Path(generated_path)
    if not generated_file.is_file():
        sys.exit(f"{generated_path} is missing")
    merged = merged_config(generated_file.read_text(), existing_path)
    if in_place:
        write_in_place(generated_path, merged)
        return
    sys.stdout.write(merged)


# `--runner-machines`: the pools' machines, one "project zone instance" a line, for deploy.sh to
# bring each one's startup script up to date. Reads no secrets.
if "--runner-machines" in sys.argv[1:]:
    for pool in RUNNER_POOLS:
        gce = pool["gce"]
        for instance in gce["instances"]:
            print(gce["project"], gce["zone"], instance)
    sys.exit(0)

if "--merge-github-app" in sys.argv[1:]:
    merge_github_app(sys.argv[1:])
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

print("# Written by deploy/gcp/server-config.py (HAL-1544). Redeploying rewrites it.")
print("\n".join(emit(config)))
