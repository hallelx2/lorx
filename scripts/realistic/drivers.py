"""Platform drivers for the realistic CI benchmark. Stdlib only."""

from __future__ import annotations

import json
import os
import shutil
import socket
import sys
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request
from typing import Any

from realistic import core

import bench_e2e  # noqa: E402
import bench_compare  # noqa: E402


FINISHED_LORX = ("passed", "failed", "cancelled", "error")
POLL_S = 0.2


def which(name: str) -> str | None:
    return shutil.which(name)


def run(cmd: list[str], **kwargs: Any) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, text=True, capture_output=True, **kwargs)


def http_text(
    method: str,
    url: str,
    headers: dict[str, str] | None = None,
    timeout: float = 60.0,
) -> str:
    hdrs = dict(headers or {})
    req = urllib.request.Request(url, headers=hdrs, method=method)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            return resp.read().decode("utf-8", "replace")
    except urllib.error.HTTPError as e:
        err = e.read().decode("utf-8", "replace")
        raise RuntimeError(f"{method} {url} -> {e.code}: {err[:400]}") from e


def ensure_binary(name: str, dest_dir: str, installer: Any) -> str:
    found = which(name)
    if found:
        return found
    os.makedirs(dest_dir, exist_ok=True)
    path = os.path.join(dest_dir, name)
    if not os.path.isfile(path):
        installer(path)
    os.chmod(path, 0o755)
    return path


def download(url: str, dest: str) -> None:
    urllib.request.urlretrieve(url, dest)


def wait_forgejo_sha(url: str, owner: str, repo: str, sha: str, token: str, timeout: float = 30.0) -> None:
    """Forgejo's API can lag a moment behind git-receive before a branch is visible."""
    deadline = time.time() + timeout
    headers = {"Authorization": f"token {token}"} if token else None
    last = None
    while time.time() < deadline:
        try:
            branches = http_json(
                "GET",
                f"{url}/api/v1/repos/{owner}/{repo}/branches",
                headers=headers,
            ) or []
        except RuntimeError as e:
            last = e
            time.sleep(0.3)
            continue
        for branch in branches:
            commit = ((branch or {}).get("commit") or {}).get("id") or ""
            if commit == sha:
                return
        last = branches
        time.sleep(0.3)
    raise RuntimeError(f"Forgejo branch for {sha} did not appear: {last}")


def http_json(
    method: str,
    url: str,
    body: Any | None = None,
    headers: dict[str, str] | None = None,
    timeout: float = 60.0,
) -> Any:
    data = None if body is None else json.dumps(body).encode("utf-8")
    hdrs = {"Accept": "application/json"}
    if headers:
        hdrs.update(headers)
    if data is not None:
        hdrs["Content-Type"] = "application/json"
    req = urllib.request.Request(url, data=data, headers=hdrs, method=method)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            payload = resp.read()
            if not payload:
                return None
            ctype = resp.headers.get("Content-Type", "")
            if "json" in ctype:
                return json.loads(payload.decode("utf-8"))
            return payload.decode("utf-8")
    except urllib.error.HTTPError as e:
        err = e.read().decode("utf-8", "replace")
        raise RuntimeError(f"{method} {url} -> {e.code}: {err[:400]}") from e


def fetch_sha(url: str, sha: str, dest: str) -> None:
    os.makedirs(dest, exist_ok=True)
    if os.path.isdir(os.path.join(dest, ".git")):
        head = run(["git", "rev-parse", "HEAD"], cwd=dest)
        if (head.stdout or "").strip() == sha:
            return
        shutil.rmtree(dest)
        os.makedirs(dest, exist_ok=True)
    bench_e2e.git(dest, ["init", "-q"])
    bench_e2e.git(dest, ["remote", "add", "origin", url])
    fetched = run(["git", "fetch", "--depth", "1", "origin", sha], cwd=dest)
    if fetched.returncode != 0:
        bench_e2e.git(dest, ["fetch", "origin", sha])
    bench_e2e.git(dest, ["checkout", "-q", "FETCH_HEAD"])
    got = run(["git", "rev-parse", "HEAD"], cwd=dest).stdout.strip()
    if got != sha:
        raise RuntimeError(f"fetched {got}, expected {sha}")


def copy_tree(src: str, dst: str) -> None:
    os.makedirs(dst, exist_ok=True)
    for root, dirs, files in os.walk(src):
        rel = os.path.relpath(root, src)
        target = dst if rel == "." else os.path.join(dst, rel)
        os.makedirs(target, exist_ok=True)
        dirs[:] = [d for d in dirs if d not in (".git", ".venv", "node_modules", "target")]
        for name in files:
            shutil.copy2(os.path.join(root, name), os.path.join(target, name))


def layout_repo(
    dest: str,
    spec: dict[str, Any],
    shape: str,
    vendor_src: str,
    realistic_dir: str,
    system: str = "github",
) -> None:
    os.makedirs(dest, exist_ok=True)
    vendor_dst = os.path.join(dest, "vendor")
    if os.path.isdir(vendor_dst):
        shutil.rmtree(vendor_dst)
    copy_tree(vendor_src, vendor_dst)
    copy_tree(os.path.join(realistic_dir, "sidecar"), os.path.join(dest, "sidecar"))
    os.makedirs(os.path.join(dest, ".cache"), exist_ok=True)
    bench = os.path.join(dest, ".bench")
    os.makedirs(bench, exist_ok=True)
    shutil.copy2(
        os.path.join(realistic_dir, "ci", "run-job.sh"),
        os.path.join(bench, "run-job.sh"),
    )
    os.chmod(os.path.join(bench, "run-job.sh"), 0o755)
    with open(os.path.join(bench, "language"), "w", encoding="utf-8") as f:
        f.write(spec["language"] + "\n")
    with open(os.path.join(bench, "workload"), "w", encoding="utf-8") as f:
        f.write(spec["id"] + "\n")
    # Workflows: write every platform's file so one checkout can be pushed anywhere.
    lorx_dir = os.path.join(dest, ".lorx", "actions")
    os.makedirs(lorx_dir, exist_ok=True)
    with open(os.path.join(lorx_dir, f"{shape}.yml"), "w", encoding="utf-8") as f:
        f.write(core.translate(spec, shape, "lorx"))
    gh = os.path.join(dest, ".github", "workflows")
    os.makedirs(gh, exist_ok=True)
    with open(os.path.join(gh, f"{shape}.yml"), "w", encoding="utf-8") as f:
        # act, Forgejo and GitHub share this path. Forgejo needs its own cache action URL.
        platform = "forgejo" if system == "forgejo" else "github"
        f.write(core.translate(spec, shape, platform))
    with open(os.path.join(dest, ".gitlab-ci.yml"), "w", encoding="utf-8") as f:
        f.write(core.translate(spec, shape, "gitlab"))
    wp = os.path.join(dest, ".woodpecker")
    os.makedirs(wp, exist_ok=True)
    with open(os.path.join(wp, f"{shape}.yml"), "w", encoding="utf-8") as f:
        f.write(core.translate(spec, shape, "woodpecker"))
    with open(os.path.join(dest, "README.md"), "w", encoding="utf-8") as f:
        f.write(f"Lorx realistic benchmark checkout of {spec['id']} @ {spec['sha']}\n")


def git_commit_all(repo: str, message: str) -> str:
    bench_e2e.git(repo, ["add", "-A"])
    # Allow an empty commit when the tree did not change.
    status = run(["git", "status", "--porcelain"], cwd=repo)
    args = [*bench_e2e.GIT_IDENT, "commit", "-qm", message]
    if not (status.stdout or "").strip():
        args.append("--allow-empty")
    bench_e2e.git(repo, args)
    return run(["git", "rev-parse", "HEAD"], cwd=repo).stdout.strip()


def touch_cold_paths(repo: str, nonce: str | int) -> None:
    """Change the paths monorepo jobs watch so a later shape still starts them."""
    vendor = os.path.join(repo, "vendor", ".bench-cell")
    os.makedirs(os.path.dirname(vendor), exist_ok=True)
    with open(vendor, "w", encoding="utf-8") as f:
        f.write(f"{nonce}\n")
    sidecar = os.path.join(repo, "sidecar", "VERSION")
    os.makedirs(os.path.dirname(sidecar), exist_ok=True)
    with open(sidecar, "w", encoding="utf-8") as f:
        f.write(f"sidecar cold {nonce}\n")


def small_commit(repo: str, shape: str, nonce: int) -> str:
    if shape == "monorepo":
        path = os.path.join(repo, "sidecar", "VERSION")
        with open(path, "w", encoding="utf-8") as f:
            f.write(f"sidecar {nonce}\n")
    else:
        path = os.path.join(repo, "vendor", ".bench-touch")
        with open(path, "w", encoding="utf-8") as f:
            f.write(f"{nonce}\n")
    return git_commit_all(repo, f"bench warm {nonce}")


class Driver:
    name = "driver"

    def setup(self) -> None:
        return None

    def wipe_caches(self) -> None:
        return None

    def run_workflow(
        self, repo_dir: str, shape: str, sha: str, timeout: float
    ) -> dict[str, Any]:
        raise NotImplementedError

    def teardown(self) -> None:
        return None


class LorxDriver(Driver):
    def __init__(self, name: str, work: str, args: Any, remote: bool = False) -> None:
        self.name = name
        self.work = work
        self.args = args
        self.remote = remote
        self.children = bench_compare.ChildProcs()
        self.client: Any = None
        self.owner = ""
        self.repo = ""
        self.url = ""
        self.token = ""
        self.state: dict[str, str] = {}
        self.pushed = False

    def setup(self) -> None:
        if self.remote:
            url = self.args.lorx_url
            core.refuse_production_url(url or "")
            if not (url and self.args.lorx_token and self.args.lorx_repo):
                raise RuntimeError("lorx-remote needs --lorx-url, --lorx-token, --lorx-repo")
            self.url = url.rstrip("/")
            self.token = self.args.lorx_token
            self.owner, self.repo = self.args.lorx_repo.split("/", 1)
            self.state = {
                "url": self.url,
                "token": self.token,
                "owner": self.owner,
                "repo": self.repo,
            }
            self.client = bench_e2e.Client(self.url, token=self.token)
            bench_e2e.wait_health(self.client)
            return

        ok, ver = bench_compare.git_version_ok()
        if not ok:
            raise RuntimeError(f"git {ver} is older than 2.45, which Lorx needs")
        profile = "debug" if self.args.debug else "release"
        bin_dir = os.path.join(bench_compare._ROOT, "target", profile)
        lorx_bin = os.path.join(bin_dir, "lorx")
        bit_bin = os.path.join(bin_dir, "bit")
        if not self.args.skip_build:
            cmd = [
                "cargo",
                "build",
                "-p",
                "lorx-server",
                "--bin",
                "lorx",
                "-p",
                "bit",
                "--bin",
                "bit",
                "--manifest-path",
                os.path.join(bench_compare._ROOT, "Cargo.toml"),
            ]
            if profile == "release":
                cmd.insert(2, "--release")
            subprocess.run(cmd, check=True)
        if not os.path.isfile(lorx_bin) or not os.path.isfile(bit_bin):
            raise RuntimeError(f"missing {lorx_bin} or {bit_bin}")
        port = bench_compare.free_port()
        url = f"http://127.0.0.1:{port}"
        data = os.path.join(self.work, "data")
        os.makedirs(data, exist_ok=True)
        env = os.environ.copy()
        env.update(
            {
                "LORX_AUTH__BREACH_CHECK": "false",
                "LORX_LOG__FORMAT": "json",
                "LORX_LOG__FILTER": "info",
                "LORX_REQUEST_TIMEOUT_MS": "300000",
            }
        )
        log_f = open(os.path.join(self.work, "server.log"), "w", encoding="utf-8")
        self.children.start(
            [lorx_bin, "serve", "--data", data, "--listen", f"127.0.0.1:{port}"],
            stdout=log_f,
            stderr=subprocess.STDOUT,
            env=env,
        )
        username = f"rb{os.getpid()}"
        ns = type("NS", (), {})()
        ns.url = url
        ns.server_log = os.path.join(self.work, "server.log")
        ns.state = os.path.join(self.work, "state.json")
        ns.username = username
        ns.password = "a sensible passphrase"
        ns.repo_name = "realistic"
        state = bench_e2e.setup_local(ns)
        runner_env = os.environ.copy()
        real_home = os.environ.get("HOME") or os.path.expanduser("~")
        runner_env["RUSTUP_HOME"] = os.environ.get("RUSTUP_HOME") or os.path.join(
            real_home, ".rustup"
        )
        cargo_bin = os.path.join(real_home, ".cargo", "bin")
        runner_env["PATH"] = os.pathsep.join(
            [cargo_bin, "/usr/local/cargo/bin", "/usr/local/bin", runner_env.get("PATH", "")]
        )
        home = os.path.join(self.work, "home")
        for key, path in (
            ("HOME", home),
            ("XDG_CONFIG_HOME", os.path.join(self.work, "config")),
            ("XDG_DATA_HOME", os.path.join(self.work, "xdg-data")),
            ("XDG_CACHE_HOME", os.path.join(self.work, "cache")),
            ("LORX_RUNNER_CONFIG", os.path.join(self.work, "runner.json")),
            ("LORX_RUNNER_DATA", os.path.join(self.work, "runner-data")),
        ):
            os.makedirs(
                path if key != "LORX_RUNNER_CONFIG" else os.path.dirname(path) or path,
                exist_ok=True,
            )
            runner_env[key] = path
        os.makedirs(runner_env["LORX_RUNNER_DATA"], exist_ok=True)
        subprocess.run(
            [
                bit_bin,
                "runner",
                "register",
                url,
                "--token",
                state["runner_token"],
                "--name",
                "realistic-runner",
            ],
            check=True,
            env=runner_env,
        )
        slots = str(self.args.lorx_slots or (os.cpu_count() or 1))
        runner_log = open(os.path.join(self.work, "runner.log"), "w", encoding="utf-8")
        self.children.start(
            [bit_bin, "runner", "run", "--slots", slots],
            stdout=runner_log,
            stderr=subprocess.STDOUT,
            env=runner_env,
        )
        self.url = url
        self.token = state["token"]
        self.owner = state["owner"]
        self.repo = state["repo"]
        self.state = state
        self.client = bench_e2e.Client(url, token=state["token"])
        self.runner_data = runner_env["LORX_RUNNER_DATA"]

    def wipe_caches(self) -> None:
        data = getattr(self, "runner_data", None)
        if data and os.path.isdir(data):
            shutil.rmtree(data, ignore_errors=True)
            os.makedirs(data, exist_ok=True)

    def _push(self, repo_dir: str) -> None:
        remotes = run(["git", "remote"], cwd=repo_dir)
        if "origin" not in (remotes.stdout or "").split():
            bench_e2e.git(
                repo_dir, ["remote", "add", "origin", bench_e2e.remote_url(self.state)]
            )
        # Each workload and shape is a new history. The bench repository is
        # disposable, so replace main instead of requiring a fast-forward.
        bench_e2e.git(repo_dir, ["push", "-q", "-f", "-u", "origin", "HEAD:main"])

    def _wait_run(self, sha: str, shape: str, timeout: float) -> dict[str, Any]:
        deadline = time.time() + timeout
        last = None
        while time.time() < deadline:
            listed = self.client.get(
                f"/api/v1/repos/{self.owner}/{self.repo}/runs?limit=20"
            )
            for item in listed.get("items") or []:
                if item.get("commit") == sha or item.get("sha") == sha:
                    if (item.get("workflow") or "") in (shape, f"{shape}.yml", ""):
                        last = item
                        if item.get("status") in FINISHED_LORX:
                            return self.client.get(
                                f"/api/v1/repos/{self.owner}/{self.repo}/runs/{item['number']}"
                            )
            time.sleep(POLL_S)
        raise RuntimeError(f"lorx run for {sha} {shape} did not finish: {last}")

    def _logs(self, detail: dict[str, Any]) -> str:
        chunks: list[str] = []
        number = detail["number"]
        for job in detail.get("jobs") or []:
            job_id = job.get("id")
            if not job_id:
                continue
            after = 0
            while True:
                page = self.client.get(
                    f"/api/v1/repos/{self.owner}/{self.repo}/runs/{number}/jobs/{job_id}/log?after={after}&limit=500"
                )
                lines = page.get("lines") or []
                if not lines:
                    break
                for line in lines:
                    if isinstance(line, dict):
                        chunks.append(str(line.get("line") or line.get("text") or ""))
                    else:
                        chunks.append(str(line))
                after = lines[-1].get("seq", after + len(lines)) if isinstance(lines[-1], dict) else after + len(lines)
                if len(lines) < 500:
                    break
        return "\n".join(chunks)

    def run_workflow(
        self, repo_dir: str, shape: str, sha: str, timeout: float
    ) -> dict[str, Any]:
        t0 = time.perf_counter()
        self._push(repo_dir)
        detail = self._wait_run(sha, shape, timeout)
        wall_ms = (time.perf_counter() - t0) * 1000.0
        logs = self._logs(detail)
        jobs = {}
        job_times = {}
        for job in detail.get("jobs") or []:
            key = job.get("key") or job.get("name") or job.get("id")
            jobs[str(key)] = job.get("status")
            started = job.get("started_at") or job.get("started")
            finished = job.get("finished_at") or job.get("finished")
            job_times[str(key)] = {"started": started, "finished": finished, "status": job.get("status")}
        return {
            "ok": detail.get("status") == "passed",
            "status": detail.get("status"),
            "wall_ms": wall_ms,
            "logs": logs,
            "jobs": jobs,
            "job_times": job_times,
            "run": detail.get("number"),
            "sha": sha,
        }

    def teardown(self) -> None:
        self.children.stop()


class ActDriver(Driver):
    name = "act"

    def __init__(self, work: str) -> None:
        self.work = work
        self.cache_path = os.path.join(work, "act-cache")
        self.artifact_path = os.path.join(work, "act-artifacts")
        # Default act host workspaces live under ~/.cache/act. Express sendFile
        # treats a hidden path segment as missing, so keep the workspace visible.
        self.action_cache_path = os.path.join(work, "act-host")

    def setup(self) -> None:
        if not which("act"):
            raise RuntimeError("act is not on PATH")
        if not which("docker"):
            raise RuntimeError("docker is required for act")
        os.makedirs(self.cache_path, exist_ok=True)
        os.makedirs(self.artifact_path, exist_ok=True)
        os.makedirs(self.action_cache_path, exist_ok=True)

    def wipe_caches(self) -> None:
        for path in (self.cache_path, self.artifact_path):
            if os.path.isdir(path):
                shutil.rmtree(path, ignore_errors=True)
            os.makedirs(path, exist_ok=True)

    def run_workflow(
        self, repo_dir: str, shape: str, sha: str, timeout: float
    ) -> dict[str, Any]:
        workflow = os.path.join(".github", "workflows", f"{shape}.yml")
        cmd = [
            "act",
            "push",
            "-W",
            workflow,
            "--pull=false",
            "-P",
            "ubuntu-latest=-self-hosted",
            "--action-cache-path",
            self.action_cache_path,
            "--cache-server-path",
            self.cache_path,
            "--artifact-server-path",
            self.artifact_path,
            "--cache-server-addr",
            "127.0.0.1",
            "--artifact-server-addr",
            "127.0.0.1",
        ]
        t0 = time.perf_counter()
        proc = subprocess.run(
            cmd,
            cwd=repo_dir,
            text=True,
            capture_output=True,
            timeout=timeout,
        )
        wall_ms = (time.perf_counter() - t0) * 1000.0
        logs = (proc.stdout or "") + (proc.stderr or "")
        return {
            "ok": proc.returncode == 0,
            "status": "passed" if proc.returncode == 0 else "failed",
            "wall_ms": wall_ms,
            "logs": logs,
            "jobs": {},
            "job_times": {},
            "run": None,
            "sha": sha,
            "exit": proc.returncode,
        }


class GitHubDriver(Driver):
    name = "github"

    def __init__(self, repo: str, token: str) -> None:
        self.repo = repo
        self.token = token
        self.api = "https://api.github.com"

    def _headers(self) -> dict[str, str]:
        return {
            "Accept": "application/vnd.github+json",
            "Authorization": f"Bearer {self.token}",
            "X-GitHub-Api-Version": "2022-11-28",
            "User-Agent": "lorx-bench-realistic",
        }

    def setup(self) -> None:
        http_json("GET", f"{self.api}/repos/{self.repo}", headers=self._headers())

    def run_workflow(
        self, repo_dir: str, shape: str, sha: str, timeout: float
    ) -> dict[str, Any]:
        remote = f"https://x-access-token:{self.token}@github.com/{self.repo}.git"
        remotes = run(["git", "remote"], cwd=repo_dir)
        if "github" not in (remotes.stdout or "").split():
            bench_e2e.git(repo_dir, ["remote", "add", "github", remote])
        t0 = time.perf_counter()
        bench_e2e.git(repo_dir, ["push", "-q", "-f", "github", "HEAD:main"])
        http_json(
            "POST",
            f"{self.api}/repos/{self.repo}/actions/workflows/{shape}.yml/dispatches",
            {"ref": "main"},
            headers=self._headers(),
        )
        run_id = None
        deadline = time.time() + 60
        while time.time() < deadline and run_id is None:
            body = http_json(
                "GET",
                f"{self.api}/repos/{self.repo}/actions/workflows/{shape}.yml/runs?event=workflow_dispatch&per_page=5",
                headers=self._headers(),
            )
            for item in (body or {}).get("workflow_runs") or []:
                run_id = item["id"]
                break
            time.sleep(0.5)
        if run_id is None:
            raise RuntimeError("GitHub did not create a run")
        detail: dict[str, Any] = {}
        deadline = time.time() + timeout
        while time.time() < deadline:
            detail = http_json(
                "GET",
                f"{self.api}/repos/{self.repo}/actions/runs/{run_id}",
                headers=self._headers(),
            ) or {}
            if detail.get("status") == "completed":
                break
            time.sleep(0.5)
        wall_ms = (time.perf_counter() - t0) * 1000.0
        jobs_body = http_json(
            "GET",
            f"{self.api}/repos/{self.repo}/actions/runs/{run_id}/jobs",
            headers=self._headers(),
        ) or {}
        jobs = {}
        job_times = {}
        logs_chunks = []
        for job in jobs_body.get("jobs") or []:
            jobs[job.get("name")] = job.get("conclusion") or job.get("status")
            job_times[job.get("name")] = {
                "started": job.get("started_at"),
                "finished": job.get("completed_at"),
            }
            try:
                log = http_json(
                    "GET",
                    f"{self.api}/repos/{self.repo}/actions/jobs/{job['id']}/logs",
                    headers=self._headers(),
                )
                if isinstance(log, str):
                    logs_chunks.append(log)
            except RuntimeError:
                pass
        return {
            "ok": detail.get("conclusion") == "success",
            "status": detail.get("conclusion"),
            "wall_ms": wall_ms,
            "logs": "\n".join(logs_chunks),
            "jobs": jobs,
            "job_times": job_times,
            "run": run_id,
            "sha": sha,
        }


class ComposeDriver(Driver):
    """Shared docker-compose lifecycle for Forgejo, GitLab and Woodpecker."""

    def __init__(self, name: str, work: str, compose_file: str) -> None:
        self.name = name
        self.work = work
        self.compose_file = compose_file

    def _compose(self, args: list[str], timeout: float = 120) -> subprocess.CompletedProcess[str]:
        cmd = ["docker", "compose", "-p", f"lorx-bench-{self.name}", "-f", self.compose_file, *args]
        return subprocess.run(cmd, text=True, capture_output=True, timeout=timeout)


class ForgejoDriver(ComposeDriver):
    def __init__(self, work: str, realistic_dir: str) -> None:
        super().__init__(
            "forgejo",
            work,
            os.path.join(realistic_dir, "compose", "forgejo.yml"),
        )
        self.url = "http://127.0.0.1:3300"
        self.user = "bench"
        self.password = "bench-forgejo-pass"
        self.token = ""
        self.repo = "realistic"
        self.children = bench_compare.ChildProcs()
        self.ready = False

    def _auth(self) -> dict[str, str]:
        return {"Authorization": f"token {self.token}"}

    def setup(self) -> None:
        if self.ready:
            return
        if not which("docker"):
            raise RuntimeError("docker is required for forgejo")
        os.makedirs(self.work, exist_ok=True)
        up = self._compose(["up", "-d"], timeout=180)
        if up.returncode != 0:
            raise RuntimeError(up.stderr or up.stdout)
        deadline = time.time() + 180
        while time.time() < deadline:
            try:
                urllib.request.urlopen(self.url + "/api/v1/version", timeout=2)
                break
            except Exception:
                time.sleep(1)
        else:
            raise RuntimeError("forgejo did not become healthy")
        subprocess.run(
            [
                "docker",
                "compose",
                "-p",
                "lorx-bench-forgejo",
                "-f",
                self.compose_file,
                "exec",
                "-T",
                "-u",
                "git",
                "forgejo",
                "forgejo",
                "admin",
                "user",
                "create",
                "--admin",
                "--username",
                self.user,
                "--password",
                self.password,
                "--email",
                "bench@lorx.test",
                "--must-change-password=false",
            ],
            check=False,
            capture_output=True,
            text=True,
        )
        token_body = http_json(
            "POST",
            f"{self.url}/api/v1/users/{self.user}/tokens",
            {"name": f"bench-{os.getpid()}", "scopes": ["all"]},
            headers={
                "Authorization": "Basic "
                + __import__("base64").b64encode(
                    f"{self.user}:{self.password}".encode()
                ).decode()
            },
        )
        self.token = (token_body or {}).get("sha1") or (token_body or {}).get("token") or ""
        if not self.token:
            raise RuntimeError(f"forgejo token create failed: {token_body}")
        try:
            http_json(
                "POST",
                f"{self.url}/api/v1/user/repos",
                {"name": self.repo, "private": False, "auto_init": False},
                headers=self._auth(),
            )
        except RuntimeError:
            pass
        runner_token = self._runner_token()
        runner_bin = ensure_binary(
            "forgejo-runner",
            os.path.join(self.work, "bin"),
            lambda dest: download(
                "https://code.forgejo.org/forgejo/runner/releases/download/"
                "v13.3.0/forgejo-runner-13.3.0-linux-amd64",
                dest,
            ),
        )
        runner_dir = os.path.join(self.work, "runner")
        os.makedirs(runner_dir, exist_ok=True)
        registered = subprocess.run(
            [
                runner_bin,
                "register",
                "--no-interactive",
                "--instance",
                self.url,
                "--token",
                runner_token,
                "--name",
                "bench-runner",
                "--labels",
                "ubuntu-latest:host",
            ],
            cwd=runner_dir,
            capture_output=True,
            text=True,
        )
        if registered.returncode != 0:
            raise RuntimeError(
                "forgejo-runner register failed: "
                + (registered.stderr or registered.stdout or "")
            )
        self.cache_dir = os.path.join(self.work, "forgejo-cache")
        os.makedirs(self.cache_dir, exist_ok=True)
        config_path = os.path.join(runner_dir, "config.yaml")
        generated = subprocess.run(
            [runner_bin, "generate-config"],
            capture_output=True,
            text=True,
        )
        config_text = generated.stdout or ""
        config_text = config_text.replace("enabled: false", "enabled: true")
        if "dir:" in config_text:
            # Point the internal cache server at a directory the harness can wipe.
            lines = []
            in_cache = False
            replaced_dir = False
            for line in config_text.splitlines():
                if line.startswith("cache:"):
                    in_cache = True
                elif line and not line.startswith(" ") and not line.startswith("#"):
                    in_cache = False
                if in_cache and line.strip().startswith("dir:"):
                    lines.append(f'  dir: "{self.cache_dir}"')
                    replaced_dir = True
                    continue
                if in_cache and line.strip().startswith("enabled:"):
                    lines.append("  enabled: true")
                    continue
                if in_cache and line.strip().startswith("host:"):
                    lines.append('  host: "127.0.0.1"')
                    continue
                lines.append(line)
            config_text = "\n".join(lines) + "\n"
            if not replaced_dir:
                config_text += f'\ncache:\n  enabled: true\n  dir: "{self.cache_dir}"\n  host: "127.0.0.1"\n'
        else:
            config_text += (
                f'\ncache:\n  enabled: true\n  dir: "{self.cache_dir}"\n'
                '  host: "127.0.0.1"\n'
            )
        with open(config_path, "w", encoding="utf-8") as f:
            f.write(config_text)
        log_f = open(os.path.join(self.work, "runner.log"), "w", encoding="utf-8")
        self.children.start(
            [runner_bin, "daemon", "-c", config_path],
            cwd=runner_dir,
            stdout=log_f,
            stderr=subprocess.STDOUT,
        )
        self.ready = True

    def quiesce_for_woodpecker(self) -> None:
        """Stop Forgejo from running CI itself while it is Woodpecker's forge.

        The checkout carries .github/workflows with on: push, so pushes for
        Woodpecker cells would also start jobs on the Forgejo runner and
        overlap with the Woodpecker jobs being measured.
        """
        http_json(
            "PATCH",
            f"{self.url}/api/v1/repos/{self.user}/{self.repo}",
            {"has_actions": False},
            headers=self._auth(),
        )
        self.children.stop()

    def wipe_caches(self) -> None:
        cache_dir = getattr(self, "cache_dir", None)
        if not cache_dir:
            return
        os.makedirs(cache_dir, exist_ok=True)
        for name in os.listdir(cache_dir):
            path = os.path.join(cache_dir, name)
            if os.path.isdir(path) and not os.path.islink(path):
                shutil.rmtree(path, ignore_errors=True)
            else:
                try:
                    os.remove(path)
                except OSError:
                    pass

    def _runner_token(self) -> str:
        gen = subprocess.run(
            [
                "docker",
                "compose",
                "-p",
                "lorx-bench-forgejo",
                "-f",
                self.compose_file,
                "exec",
                "-T",
                "-u",
                "git",
                "forgejo",
                "forgejo",
                "forgejo-cli",
                "actions",
                "generate-runner-token",
            ],
            capture_output=True,
            text=True,
        )
        token = ""
        for line in (gen.stdout or "").splitlines():
            line = line.strip()
            if line and " " not in line and len(line) >= 16:
                token = line
        if token:
            return token
        for path in (
            "/api/v1/admin/runners/registration-token",
            "/api/v1/admin/actions/runners/registration-token",
        ):
            try:
                body = http_json("GET", self.url + path, headers=self._auth())
            except RuntimeError:
                try:
                    body = http_json("POST", self.url + path, {}, headers=self._auth())
                except RuntimeError:
                    continue
            if isinstance(body, dict):
                token = str(body.get("token") or "")
            elif isinstance(body, str):
                token = body.strip()
            if token:
                return token
        raise RuntimeError(
            "could not obtain a Forgejo runner registration token: "
            + (gen.stderr or gen.stdout or "")
        )

    def run_workflow(
        self, repo_dir: str, shape: str, sha: str, timeout: float
    ) -> dict[str, Any]:
        remote = (
            f"http://{self.user}:{self.password}@127.0.0.1:3300/"
            f"{self.user}/{self.repo}.git"
        )
        remotes = run(["git", "remote"], cwd=repo_dir)
        if "forgejo" not in (remotes.stdout or "").split():
            bench_e2e.git(repo_dir, ["remote", "add", "forgejo", remote])
        t0 = time.perf_counter()
        bench_e2e.git(repo_dir, ["push", "-q", "-f", "forgejo", "HEAD:main"])
        wait_forgejo_sha(self.url, self.user, self.repo, sha, self.token)
        deadline = time.time() + timeout
        detail: dict[str, Any] = {}
        while time.time() < deadline:
            try:
                body = http_json(
                    "GET",
                    f"{self.url}/api/v1/repos/{self.user}/{self.repo}/actions/runs"
                    f"?head_sha={sha}&limit=10",
                    headers=self._auth(),
                )
            except RuntimeError:
                body = None
            runs = []
            if isinstance(body, dict):
                runs = body.get("workflow_runs") or body.get("runs") or []
            elif isinstance(body, list):
                runs = body
            if runs:
                detail = runs[0]
                status = str(
                    detail.get("status") or detail.get("conclusion") or ""
                ).lower()
                if status in (
                    "success",
                    "failure",
                    "completed",
                    "cancelled",
                    "skipped",
                ):
                    break
            time.sleep(0.5)
        wall_ms = (time.perf_counter() - t0) * 1000.0
        run_id = detail.get("id")
        jobs: dict[str, str] = {}
        job_times: dict[str, Any] = {}
        logs: list[str] = []
        if run_id is not None:
            try:
                listed = http_json(
                    "GET",
                    f"{self.url}/api/v1/repos/{self.user}/{self.repo}/actions/runs/{run_id}/jobs",
                    headers=self._auth(),
                )
            except RuntimeError:
                listed = None
            job_items = []
            if isinstance(listed, dict):
                job_items = listed.get("jobs") or listed.get("workflow_jobs") or []
            elif isinstance(listed, list):
                job_items = listed
            for job in job_items:
                name = str(job.get("name") or job.get("id"))
                jobs[name] = str(job.get("conclusion") or job.get("status") or "")
                job_times[name] = {
                    "started": job.get("started_at") or job.get("started"),
                    "finished": job.get("completed_at") or job.get("stopped"),
                }
                job_id = job.get("id")
                if job_id is None:
                    continue
                try:
                    logs.append(
                        http_text(
                            "GET",
                            f"{self.url}/api/v1/repos/{self.user}/{self.repo}/actions/jobs/{job_id}/logs",
                            headers=self._auth(),
                        )
                    )
                except RuntimeError:
                    pass
        status = str(detail.get("status") or detail.get("conclusion") or "")
        ok = status.lower() in ("success", "completed")
        return {
            "ok": ok,
            "status": status,
            "wall_ms": wall_ms,
            "logs": "\n".join(logs),
            "jobs": jobs,
            "job_times": job_times,
            "run": run_id,
            "sha": sha,
        }

    def teardown(self) -> None:
        self.children.stop()
        self._compose(["down", "-v"], timeout=120)
        self.ready = False


class GitLabDriver(ComposeDriver):
    def __init__(self, work: str, realistic_dir: str) -> None:
        super().__init__(
            "gitlab",
            work,
            os.path.join(realistic_dir, "compose", "gitlab.yml"),
        )
        self.url = "http://127.0.0.1:8929"
        self.token = "lorxbenchgitlabtoken0001"
        self.project_id: int | None = None
        self.children = bench_compare.ChildProcs()

    def _headers(self) -> dict[str, str]:
        return {"PRIVATE-TOKEN": self.token}

    def setup(self) -> None:
        if not which("docker"):
            raise RuntimeError("docker is required for gitlab")
        os.makedirs(self.work, exist_ok=True)
        up = self._compose(["up", "-d"], timeout=300)
        if up.returncode != 0:
            raise RuntimeError(up.stderr or up.stdout)
        deadline = time.time() + 900
        while time.time() < deadline:
            try:
                urllib.request.urlopen(self.url + "/users/sign_in", timeout=3)
                break
            except Exception:
                time.sleep(3)
        else:
            raise RuntimeError("gitlab did not become healthy")
        rails = None
        rails_deadline = time.time() + 300
        while time.time() < rails_deadline:
            rails = subprocess.run(
                [
                "docker",
                "compose",
                "-p",
                "lorx-bench-gitlab",
                "-f",
                self.compose_file,
                "exec",
                "-T",
                "gitlab",
                "gitlab-rails",
                    "runner",
                    "token = User.find_by_username('root').personal_access_tokens.create("
                    "scopes: [:api, :read_repository, :write_repository], name: 'bench', "
                    "expires_at: 7.days.from_now); "
                    "token.set_token('lorxbenchgitlabtoken0001'); token.save!; puts token.token",
                ],
                capture_output=True,
                text=True,
                timeout=180,
            )
            if rails.returncode == 0 and "lorxbenchgitlabtoken0001" in (rails.stdout or ""):
                break
            time.sleep(5)
        else:
            err = ""
            if rails is not None:
                err = (rails.stderr or rails.stdout or "")[:400]
            raise RuntimeError("gitlab token create failed: " + err)
        try:
            proj = http_json(
                "POST",
                f"{self.url}/api/v4/projects",
                {
                    "name": "realistic",
                    "visibility": "private",
                    "initialize_with_readme": False,
                },
                headers=self._headers(),
            )
            self.project_id = int(proj["id"])
        except RuntimeError:
            listed = http_json(
                "GET",
                f"{self.url}/api/v4/projects?search=realistic",
                headers=self._headers(),
            )
            if listed:
                self.project_id = int(listed[0]["id"])
        if self.project_id is None:
            raise RuntimeError("could not create GitLab project")
        self.allow_force_push_main()
        runner = http_json(
            "POST",
            f"{self.url}/api/v4/user/runners",
            {
                "runner_type": "instance_type",
                "description": "bench",
                "run_untagged": True,
            },
            headers=self._headers(),
        )
        auth = (runner or {}).get("token")
        if not auth:
            raise RuntimeError(f"GitLab runner create failed: {runner}")
        runner_bin = ensure_binary(
            "gitlab-runner",
            os.path.join(self.work, "bin"),
            lambda dest: download(
                "https://gitlab-runner-downloads.s3.amazonaws.com/latest/binaries/"
                "gitlab-runner-linux-amd64",
                dest,
            ),
        )
        config = os.path.join(self.work, "gitlab-runner.toml")
        self.builds_dir = os.path.join(self.work, "gitlab-builds")
        self.cache_dir = os.path.join(self.work, "gitlab-cache")
        os.makedirs(self.builds_dir, exist_ok=True)
        os.makedirs(self.cache_dir, exist_ok=True)
        registered = subprocess.run(
            [
                runner_bin,
                "register",
                "--non-interactive",
                "--config",
                config,
                "--url",
                self.url,
                "--token",
                auth,
                "--executor",
                "shell",
                "--builds-dir",
                self.builds_dir,
                "--cache-dir",
                self.cache_dir,
            ],
            cwd=self.work,
            capture_output=True,
            text=True,
        )
        if registered.returncode != 0:
            raise RuntimeError(
                "gitlab-runner register failed: "
                + (registered.stderr or registered.stdout or "")
            )
        if os.path.isfile(config):
            text = open(config, encoding="utf-8").read()
            if 'executor = "shell"' not in text and "executor = 'shell'" not in text:
                with open(config, "a", encoding="utf-8") as f:
                    f.write('\n  executor = "shell"\n')
        log_f = open(os.path.join(self.work, "runner.log"), "w", encoding="utf-8")
        self.children.start(
            [runner_bin, "run", "--config", config, "--working-directory", self.work],
            cwd=self.work,
            stdout=log_f,
            stderr=subprocess.STDOUT,
        )

    def allow_force_push_main(self) -> None:
        """Let the benchmark replace `main` on its disposable GitLab project.

        GitLab protects the default branch of new projects, which rejects the
        force-push that resets `main` for every cell. Turn off default branch
        protection for the instance and unprotect every protected branch on
        the benchmark project.
        """
        try:
            http_json(
                "PUT",
                f"{self.url}/api/v4/application/settings?default_branch_protection=0",
                headers=self._headers(),
            )
        except RuntimeError as exc:
            print(f"gitlab: could not change default branch protection: {exc}", file=sys.stderr)
        if self.project_id is None:
            return
        try:
            protected = http_json(
                "GET",
                f"{self.url}/api/v4/projects/{self.project_id}/protected_branches",
                headers=self._headers(),
            ) or []
        except RuntimeError:
            protected = []
        for branch in protected:
            name = branch.get("name") if isinstance(branch, dict) else None
            if not name:
                continue
            try:
                http_json(
                    "DELETE",
                    f"{self.url}/api/v4/projects/{self.project_id}/protected_branches/"
                    + urllib.parse.quote(str(name), safe=""),
                    headers=self._headers(),
                )
            except RuntimeError as exc:
                print(f"gitlab: could not unprotect {name}: {exc}", file=sys.stderr)

    def wipe_caches(self) -> None:
        cache_dir = getattr(self, "cache_dir", None)
        if cache_dir and os.path.isdir(cache_dir):
            shutil.rmtree(cache_dir, ignore_errors=True)
            os.makedirs(cache_dir, exist_ok=True)
        builds_dir = getattr(self, "builds_dir", None)
        if builds_dir and os.path.isdir(builds_dir):
            shutil.rmtree(builds_dir, ignore_errors=True)
            os.makedirs(builds_dir, exist_ok=True)

    def run_workflow(
        self, repo_dir: str, shape: str, sha: str, timeout: float
    ) -> dict[str, Any]:
        remote = (
            f"http://root:{self.token}@127.0.0.1:8929/root/realistic.git"
        )
        remotes = run(["git", "remote"], cwd=repo_dir)
        if "gitlab" not in (remotes.stdout or "").split():
            bench_e2e.git(repo_dir, ["remote", "add", "gitlab", remote])
        self.allow_force_push_main()
        t0 = time.perf_counter()
        bench_e2e.git(repo_dir, ["push", "-q", "-f", "gitlab", "HEAD:main"])
        deadline = time.time() + timeout
        pipe = None
        while time.time() < deadline:
            pipes = http_json(
                "GET",
                f"{self.url}/api/v4/projects/{self.project_id}/pipelines?sha={sha}",
                headers=self._headers(),
            ) or []
            if pipes:
                pipe = pipes[0]
                if pipe.get("status") in ("success", "failed", "canceled"):
                    break
            time.sleep(1)
        wall_ms = (time.perf_counter() - t0) * 1000.0
        jobs = {}
        job_times = {}
        logs = []
        if pipe:
            listed = http_json(
                "GET",
                f"{self.url}/api/v4/projects/{self.project_id}/pipelines/{pipe['id']}/jobs",
                headers=self._headers(),
            ) or []
            for job in listed:
                jobs[job.get("name")] = job.get("status")
                job_times[job.get("name")] = {
                    "started": job.get("started_at"),
                    "finished": job.get("finished_at"),
                }
                try:
                    trace = http_text(
                        "GET",
                        f"{self.url}/api/v4/projects/{self.project_id}/jobs/{job['id']}/trace",
                        headers=self._headers(),
                    )
                    logs.append(trace)
                except RuntimeError:
                    pass
        return {
            "ok": (pipe or {}).get("status") == "success",
            "status": (pipe or {}).get("status"),
            "wall_ms": wall_ms,
            "logs": "\n".join(logs),
            "jobs": jobs,
            "job_times": job_times,
            "run": (pipe or {}).get("id"),
            "sha": sha,
        }

    def teardown(self) -> None:
        self.children.stop()
        self._compose(["down", "-v"], timeout=180)


def _woodpecker_log_text(payload: Any) -> str:
    if payload is None:
        return ""
    if isinstance(payload, str):
        return payload
    lines: list[str] = []
    items = payload if isinstance(payload, list) else [payload]
    for item in items:
        if isinstance(item, str):
            lines.append(item)
            continue
        if not isinstance(item, dict):
            continue
        data = item.get("data") or item.get("line") or item.get("out") or ""
        if isinstance(data, str) and data:
            try:
                import base64

                decoded = base64.b64decode(data, validate=True).decode("utf-8", "replace")
                lines.append(decoded)
                continue
            except Exception:
                lines.append(data)
    return "\n".join(lines)


class WoodpeckerDriver(Driver):
    name = "woodpecker"

    def __init__(self, work: str, realistic_dir: str, forgejo: ForgejoDriver) -> None:
        self.work = work
        self.realistic_dir = realistic_dir
        self.forgejo = forgejo
        self.url = "http://127.0.0.1:8000"
        self.token = ""
        self.repo_id: int | None = None
        self.compose = os.path.join(realistic_dir, "compose", "woodpecker.yml")
        self.children = bench_compare.ChildProcs()
        self.cache_dir = core.WOODPECKER_HOST_CACHE

    def _headers(self) -> dict[str, str]:
        return {"Authorization": f"Bearer {self.token}"}

    def setup(self) -> None:
        from realistic import oauth

        os.makedirs(self.work, exist_ok=True)
        os.makedirs(self.cache_dir, exist_ok=True)
        os.makedirs(core.WOODPECKER_JOB_CACHES, exist_ok=True)
        self.forgejo.setup()
        self.forgejo.quiesce_for_woodpecker()
        client_id, client_secret = oauth.create_oauth_app(
            self.forgejo.url, self.forgejo.user, self.forgejo.password, self.url
        )
        os.environ["WOODPECKER_FORGEJO_CLIENT"] = client_id
        os.environ["WOODPECKER_FORGEJO_SECRET"] = client_secret
        os.environ.setdefault("WOODPECKER_AGENT_SECRET", os.urandom(16).hex())
        up = subprocess.run(
            ["docker", "compose", "-p", "lorx-bench-woodpecker", "-f", self.compose, "up", "-d"],
            capture_output=True,
            text=True,
            timeout=180,
        )
        if up.returncode != 0:
            raise RuntimeError(up.stderr or up.stdout)
        deadline = time.time() + 120
        while time.time() < deadline:
            try:
                urllib.request.urlopen(self.url, timeout=2)
                break
            except Exception:
                time.sleep(1)
        else:
            raise RuntimeError("woodpecker did not become healthy")
        self.token = oauth.login_and_token(
            woodpecker_url=self.url,
            forgejo_url=self.forgejo.url,
            username=self.forgejo.user,
            password=self.forgejo.password,
        )
        agent_bin = ensure_binary(
            "woodpecker-agent",
            os.path.join(self.work, "bin"),
            self._install_agent,
        )
        plugin_dir = os.path.join(self.work, "bin")
        os.makedirs(plugin_dir, exist_ok=True)
        if not which("plugin-git"):
            plugin_path = os.path.join(plugin_dir, "plugin-git")
            if not os.path.isfile(plugin_path):
                download(
                    "https://github.com/woodpecker-ci/plugin-git/releases/download/"
                    "2.12.1/linux-amd64_plugin-git",
                    plugin_path,
                )
            os.chmod(plugin_path, 0o755)
        env = os.environ.copy()
        real_home = os.environ.get("HOME") or os.path.expanduser("~")
        env["RUSTUP_HOME"] = os.environ.get("RUSTUP_HOME") or os.path.join(
            real_home, ".rustup"
        )
        env["PATH"] = os.pathsep.join(
            [
                plugin_dir,
                os.path.join(real_home, ".cargo", "bin"),
                "/usr/local/cargo/bin",
                env.get("PATH", ""),
            ]
        )
        env["WOODPECKER_SERVER"] = "127.0.0.1:9000"
        env["WOODPECKER_AGENT_SECRET"] = os.environ["WOODPECKER_AGENT_SECRET"]
        env["WOODPECKER_BACKEND"] = "local"
        env["WOODPECKER_MAX_WORKFLOWS"] = "4"
        env["WOODPECKER_BACKEND_LOCAL_PLUGIN_GIT_VERSION"] = "2.12.1"
        env["WOODPECKER_HEALTHCHECK"] = "false"
        env["WOODPECKER_AGENT_CONFIG_FILE"] = os.path.join(self.work, "agent.conf")
        env["HOME"] = os.path.join(self.work, "home")
        os.makedirs(env["HOME"], exist_ok=True)
        log_f = open(os.path.join(self.work, "agent.log"), "w", encoding="utf-8")
        self.children.start(
            [agent_bin],
            cwd=self.work,
            stdout=log_f,
            stderr=subprocess.STDOUT,
            env=env,
        )
        self._activate_repo()

    def _install_agent(self, dest: str) -> None:
        import tarfile

        tgz = dest + ".tgz"
        download(
            "https://github.com/woodpecker-ci/woodpecker/releases/download/"
            "v3.21.0/woodpecker-agent_linux_amd64.tar.gz",
            tgz,
        )
        with tarfile.open(tgz, "r:gz") as tar:
            member = None
            for item in tar.getmembers():
                if os.path.basename(item.name) == "woodpecker-agent":
                    member = item
                    break
            if member is None:
                raise RuntimeError("woodpecker-agent archive has no binary")
            extracted = tar.extractfile(member)
            if extracted is None:
                raise RuntimeError("could not extract woodpecker-agent")
            with open(dest, "wb") as out:
                out.write(extracted.read())

    def _activate_repo(self) -> None:
        repos = http_json(
            "GET",
            f"{self.url}/api/user/repos?all=true",
            headers=self._headers(),
        ) or []
        if isinstance(repos, dict):
            repos = repos.get("repos") or repos.get("data") or []
        for item in repos:
            name = item.get("name") or ""
            full = item.get("full_name") or ""
            if name == self.forgejo.repo or full.endswith("/" + self.forgejo.repo):
                remote_id = item.get("forge_remote_id") or item.get("id")
                activated = None
                try:
                    activated = http_json(
                        "POST",
                        f"{self.url}/api/repos?forge_remote_id={remote_id}",
                        headers=self._headers(),
                    )
                except RuntimeError:
                    activated = None
                repo_id = None
                if isinstance(activated, dict) and activated.get("id") is not None:
                    repo_id = activated.get("id")
                elif item.get("id") is not None:
                    repo_id = item.get("id")
                if repo_id is None:
                    listed = http_json(
                        "GET",
                        f"{self.url}/api/user/repos",
                        headers=self._headers(),
                    ) or []
                    if isinstance(listed, dict):
                        listed = listed.get("repos") or []
                    for active in listed:
                        aname = active.get("name") or ""
                        afull = active.get("full_name") or ""
                        if aname == self.forgejo.repo or afull.endswith("/" + self.forgejo.repo):
                            repo_id = active.get("id")
                            break
                if repo_id is None:
                    raise RuntimeError(f"woodpecker repo activate failed: {item}")
                self.repo_id = int(repo_id)
                return

    def run_workflow(
        self, repo_dir: str, shape: str, sha: str, timeout: float
    ) -> dict[str, Any]:
        t0 = time.perf_counter()
        remote = (
            f"http://{self.forgejo.user}:{self.forgejo.password}"
            f"@127.0.0.1:3300/{self.forgejo.user}/{self.forgejo.repo}.git"
        )
        remotes = run(["git", "remote"], cwd=repo_dir)
        if "forgejo" not in (remotes.stdout or "").split():
            bench_e2e.git(repo_dir, ["remote", "add", "forgejo", remote])
        bench_e2e.git(repo_dir, ["push", "-q", "-f", "forgejo", "HEAD:main"])
        wait_forgejo_sha(
            self.forgejo.url, self.forgejo.user, self.forgejo.repo, sha, self.forgejo.token
        )
        if self.repo_id is None:
            self._activate_repo()
        if self.repo_id is None:
            raise RuntimeError("woodpecker repo is not activated")
        created = http_json(
            "POST",
            f"{self.url}/api/repos/{self.repo_id}/pipelines",
            {"branch": "main"},
            headers=self._headers(),
        )
        number = (created or {}).get("number")
        deadline = time.time() + timeout
        detail: dict[str, Any] = {}
        while time.time() < deadline:
            detail = http_json(
                "GET",
                f"{self.url}/api/repos/{self.repo_id}/pipelines/{number}",
                headers=self._headers(),
            ) or {}
            status = str(detail.get("status") or "").lower()
            if status in ("success", "failure", "error", "killed"):
                break
            time.sleep(0.5)
        wall_ms = (time.perf_counter() - t0) * 1000.0
        self.clear_job_caches()
        logs: list[str] = []
        jobs: dict[str, str] = {}
        job_times: dict[str, Any] = {}
        workflows = detail.get("workflows") or detail.get("procs") or []
        steps: list[dict[str, Any]] = []
        for wf in workflows:
            children = wf.get("children") or wf.get("steps") or []
            if children:
                steps.extend(children)
            else:
                steps.append(wf)
        for step in steps:
            name = str(step.get("name") or step.get("pid") or step.get("id"))
            jobs[name] = str(step.get("state") or step.get("status") or "")
            job_times[name] = {
                "started": step.get("started") or step.get("started_at"),
                "finished": step.get("finished") or step.get("finished_at"),
            }
            sid = step.get("id") or step.get("pid")
            if sid is None or name == "clone":
                continue
            text = ""
            for _ in range(20):
                try:
                    payload = http_json(
                        "GET",
                        f"{self.url}/api/repos/{self.repo_id}/logs/{number}/{sid}",
                        headers=self._headers(),
                    )
                    text = _woodpecker_log_text(payload)
                except RuntimeError:
                    text = ""
                if "LORX_BENCH_VERIFY" in text:
                    break
                time.sleep(0.3)
            if text:
                logs.append(text)
        return {
            "ok": str(detail.get("status") or "").lower() == "success",
            "status": detail.get("status"),
            "wall_ms": wall_ms,
            "logs": "\n".join(logs),
            "jobs": jobs,
            "job_times": job_times,
            "run": number,
            "sha": sha,
        }

    def clear_job_caches(self) -> None:
        """Drop per-job cache copies; their contents were saved back already."""
        jobs_dir = core.WOODPECKER_JOB_CACHES
        if os.path.isdir(jobs_dir):
            for name in os.listdir(jobs_dir):
                shutil.rmtree(os.path.join(jobs_dir, name), ignore_errors=True)

    def wipe_caches(self) -> None:
        for path in (self.cache_dir, core.WOODPECKER_JOB_CACHES):
            if os.path.isdir(path):
                shutil.rmtree(path, ignore_errors=True)
            os.makedirs(path, exist_ok=True)

    def teardown(self) -> None:
        self.children.stop()
        subprocess.run(
            ["docker", "compose", "-p", "lorx-bench-woodpecker", "-f", self.compose, "down", "-v"],
            capture_output=True,
            text=True,
        )
