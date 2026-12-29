"""Provision a fresh Debian 13 (or compatible) host for the realistic suite."""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
from typing import Callable


def _run(cmd: list[str], check: bool = True) -> subprocess.CompletedProcess[str]:
    print("+", " ".join(cmd), file=sys.stderr)
    return subprocess.run(cmd, check=check, text=True)


def _have(name: str) -> bool:
    return shutil.which(name) is not None


def provision(log: Callable[[str], None] | None = None) -> None:
    emit = log or (lambda m: print(m, file=sys.stderr))
    if os.geteuid() != 0 and not _have("sudo"):
        raise RuntimeError("provision needs root or sudo")
    apt = ["sudo", "apt-get"] if os.geteuid() != 0 else ["apt-get"]
    env = os.environ.copy()
    env["DEBIAN_FRONTEND"] = "noninteractive"
    emit("apt packages")
    subprocess.run(apt + ["update", "-qq"], check=True, env=env)
    subprocess.run(
        apt
        + [
            "install",
            "-y",
            "-qq",
            "ca-certificates",
            "curl",
            "git",
            "python3",
            "python3-venv",
            "python3-pip",
            "build-essential",
            "pkg-config",
            "libssl-dev",
            "libcurl4-openssl-dev",
            "docker.io",
            "docker-compose-v2",
            "nodejs",
            "npm",
            "golang-go",
        ],
        check=True,
        env=env,
    )
    if not _have("docker"):
        raise RuntimeError("docker did not install")
    subprocess.run(["sudo", "systemctl", "enable", "--now", "docker"], check=False)
    # git 2.45+ if the distro git is older
    ver = subprocess.run(["git", "--version"], capture_output=True, text=True)
    emit(ver.stdout.strip())
    parts = (ver.stdout or "").split()
    git_ver = parts[2] if len(parts) >= 3 else "0"
    major_minor = git_ver.split(".")
    try:
        too_old = int(major_minor[0]) < 2 or (
            int(major_minor[0]) == 2 and int(major_minor[1]) < 45
        )
    except (ValueError, IndexError):
        too_old = True
    if too_old:
        emit("building git 2.47.1")
        subprocess.run(
            [
                "bash",
                "-lc",
                "cd /tmp && curl -fsSL https://www.kernel.org/pub/software/scm/git/git-2.47.1.tar.gz | tar xz && "
                "cd git-2.47.1 && make -j$(nproc) prefix=/usr/local NO_TCLTK=1 && "
                "sudo make prefix=/usr/local NO_TCLTK=1 install",
            ],
            check=True,
        )
    if not _have("rustc") or not _have("cargo"):
        emit("installing rustup stable")
        subprocess.run(
            [
                "bash",
                "-lc",
                "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal",
            ],
            check=True,
        )
    if not _have("act"):
        emit("installing act")
        subprocess.run(
            [
                "bash",
                "-lc",
                "curl -fsSL -o /tmp/act.tgz https://github.com/nektos/act/releases/download/v0.2.84/act_Linux_x86_64.tar.gz && "
                "sudo tar -xzf /tmp/act.tgz -C /usr/local/bin act",
            ],
            check=True,
        )
    if not _have("cargo-nextest"):
        emit("installing cargo-nextest")
        subprocess.run(
            [
                "bash",
                "-lc",
                "curl -LsSf https://get.nexte.st/0.9.114/linux | tar zxf - -C /tmp && "
                "sudo mv /tmp/cargo-nextest /usr/local/bin/cargo-nextest",
            ],
            check=True,
        )
    arch = os.uname().machine
    amd64 = arch in ("x86_64", "amd64")
    if not amd64:
        emit(f"runner binaries are pinned for linux amd64; this host is {arch}")
    if not _have("forgejo-runner"):
        emit("installing forgejo-runner 13.3.0")
        subprocess.run(
            [
                "bash",
                "-lc",
                "curl -fsSL -o /tmp/forgejo-runner "
                "https://code.forgejo.org/forgejo/runner/releases/download/v13.3.0/forgejo-runner-13.3.0-linux-amd64 && "
                "sudo install -m 0755 /tmp/forgejo-runner /usr/local/bin/forgejo-runner",
            ],
            check=True,
        )
    if not _have("gitlab-runner"):
        emit("installing gitlab-runner")
        subprocess.run(
            [
                "bash",
                "-lc",
                "curl -fsSL -o /tmp/gitlab-runner "
                "https://gitlab-runner-downloads.s3.amazonaws.com/latest/binaries/gitlab-runner-linux-amd64 && "
                "sudo install -m 0755 /tmp/gitlab-runner /usr/local/bin/gitlab-runner",
            ],
            check=True,
        )
    if not _have("woodpecker-agent"):
        emit("installing woodpecker-agent 3.21.0")
        subprocess.run(
            [
                "bash",
                "-lc",
                "curl -fsSL -o /tmp/woodpecker-agent.tgz "
                "https://github.com/woodpecker-ci/woodpecker/releases/download/v3.21.0/woodpecker-agent_linux_amd64.tar.gz && "
                "tar -xzf /tmp/woodpecker-agent.tgz -C /tmp woodpecker-agent && "
                "sudo install -m 0755 /tmp/woodpecker-agent /usr/local/bin/woodpecker-agent",
            ],
            check=True,
        )
    if not _have("plugin-git"):
        emit("installing plugin-git 2.12.1")
        subprocess.run(
            [
                "bash",
                "-lc",
                "curl -fsSL -o /tmp/plugin-git "
                "https://github.com/woodpecker-ci/plugin-git/releases/download/2.12.1/linux-amd64_plugin-git && "
                "sudo install -m 0755 /tmp/plugin-git /usr/local/bin/plugin-git",
            ],
            check=True,
        )
    emit("provision complete")
