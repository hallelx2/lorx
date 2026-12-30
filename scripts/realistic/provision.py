"""Provision a fresh Debian 13 (or compatible) host for the realistic suite."""

from __future__ import annotations

import getpass
import os
import shutil
import subprocess
import sys
from typing import Callable

RUST_PIN = "1.85.0"


def _run(cmd: list[str], check: bool = True) -> subprocess.CompletedProcess[str]:
    print("+", " ".join(cmd), file=sys.stderr)
    return subprocess.run(cmd, check=check, text=True)


def _have(name: str) -> bool:
    return shutil.which(name) is not None


def _priv(cmd: list[str]) -> list[str]:
    if os.geteuid() == 0:
        return cmd
    return ["sudo", *cmd]


def os_release(path: str = "/etc/os-release") -> dict[str, str]:
    data: dict[str, str] = {}
    try:
        with open(path, encoding="utf-8") as f:
            for line in f:
                line = line.strip()
                if not line or line.startswith("#") or "=" not in line:
                    continue
                key, value = line.split("=", 1)
                data[key] = value.strip().strip('"')
    except OSError:
        pass
    return data


def compose_package(release: dict[str, str] | None = None) -> str:
    """Debian 13 ships Compose V2 as `docker-compose`. Ubuntu uses `docker-compose-v2`."""
    info = release if release is not None else os_release()
    distro = (info.get("ID") or "").lower()
    version = info.get("VERSION_ID") or "0"
    try:
        major = int(version.split(".", 1)[0])
    except ValueError:
        major = 0
    if distro == "debian" and major >= 13:
        return "docker-compose"
    return "docker-compose-v2"


def cargo_bin_dir() -> str:
    return os.path.join(os.path.expanduser("~"), ".cargo", "bin")


def ensure_cargo_on_path() -> None:
    bindir = cargo_bin_dir()
    path = os.environ.get("PATH", "")
    parts = path.split(os.pathsep) if path else []
    if bindir not in parts:
        os.environ["PATH"] = bindir + os.pathsep + path
    rustup_home = os.environ.get("RUSTUP_HOME") or os.path.join(
        os.path.expanduser("~"), ".rustup"
    )
    if os.path.isdir(rustup_home):
        os.environ["RUSTUP_HOME"] = rustup_home


def _link_rust_tools() -> None:
    bindir = cargo_bin_dir()
    for name in ("cargo", "rustc", "rustup"):
        src = os.path.join(bindir, name)
        if not os.path.exists(src):
            continue
        dest = os.path.join("/usr/local/bin", name)
        _run(_priv(["ln", "-sfn", src, dest]), check=False)


def _print_versions(emit: Callable[[str], None]) -> None:
    commands = (
        ["git", "--version"],
        ["docker", "--version"],
        ["docker", "compose", "version"],
        ["cargo", "--version"],
        ["rustc", "--version"],
        ["go", "version"],
        ["node", "--version"],
        ["python3", "--version"],
        ["act", "--version"],
    )
    for cmd in commands:
        if not _have(cmd[0]):
            emit(f"{cmd[0]}: missing")
            continue
        proc = subprocess.run(cmd, capture_output=True, text=True)
        text = (proc.stdout or proc.stderr or "").strip().splitlines()
        emit(text[0] if text else f"{' '.join(cmd)}: exit {proc.returncode}")


def provision(log: Callable[[str], None] | None = None) -> None:
    emit = log or (lambda m: print(m, file=sys.stderr))
    if os.geteuid() != 0 and not _have("sudo"):
        raise RuntimeError("provision needs root or sudo")
    apt = _priv(["apt-get"])
    env = os.environ.copy()
    env["DEBIAN_FRONTEND"] = "noninteractive"
    emit("apt packages")
    subprocess.run(apt + ["update", "-qq"], check=True, env=env)
    compose = compose_package()
    emit(f"compose package {compose}")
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
            "libpcre2-dev",
            "docker.io",
            compose,
            "nodejs",
            "npm",
            "golang-go",
            # Woodpecker's git plugin runs git-lfs while cloning; without it
            # clone steps fail and later jobs are skipped.
            "git-lfs",
        ],
        check=True,
        env=env,
    )
    if not _have("docker"):
        raise RuntimeError("docker did not install")
    subprocess.run(_priv(["systemctl", "enable", "--now", "docker"]), check=False)
    if os.geteuid() != 0:
        user = getpass.getuser()
        subprocess.run(_priv(["usermod", "-aG", "docker", user]), check=False)
        emit(
            "added the current user to the docker group; "
            "start a new login session before running the suite"
        )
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
    ensure_cargo_on_path()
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
        ensure_cargo_on_path()
    emit(f"installing pinned Rust {RUST_PIN} with rustfmt and clippy")
    subprocess.run(
        [
            "rustup",
            "toolchain",
            "install",
            RUST_PIN,
            "--profile",
            "minimal",
            "--component",
            "rustfmt",
            "--component",
            "clippy",
        ],
        check=True,
    )
    _link_rust_tools()
    ensure_cargo_on_path()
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
    _print_versions(emit)
    emit("provision complete")
