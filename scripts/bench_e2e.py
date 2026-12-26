#!/usr/bin/env python3
"""End-to-end Lorx measurements used by scripts/bench-e2e.sh.

Stdlib only. Prints a Markdown table to stdout and writes JSON when --json is set.
"""

from __future__ import annotations

import argparse
import http.cookiejar
import json
import math
import os
import re
import statistics
import subprocess
import sys
import time
import urllib.error
import urllib.request
from typing import Any


CODE_RE = re.compile(r"\b(\d{6}) is your Lorx code\b")


def percentile(samples: list[float], p: float) -> float:
    """Nearest-rank percentile. `samples` need not be sorted."""
    if not samples:
        raise ValueError("no samples")
    ordered = sorted(samples)
    rank = max(1, math.ceil(p / 100.0 * len(ordered)))
    return ordered[rank - 1]


def summarize(samples: list[float]) -> dict[str, float]:
    return {
        "n": float(len(samples)),
        "min": min(samples),
        "p50": percentile(samples, 50),
        "p95": percentile(samples, 95),
        "p99": percentile(samples, 99),
        "max": max(samples),
        "mean": statistics.fmean(samples),
    }


class HttpError(RuntimeError):
    def __init__(self, status: int, body: str, url: str) -> None:
        super().__init__(f"{status} {url}: {body[:500]}")
        self.status = status
        self.body = body


class Client:
    def __init__(self, base: str, token: str | None = None) -> None:
        self.base = base.rstrip("/")
        self.token = token
        self.csrf: str | None = None
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(self.jar)
        )

    def url(self, path: str) -> str:
        if path.startswith("http://") or path.startswith("https://"):
            return path
        return self.base + path

    def request(
        self,
        method: str,
        path: str,
        body: Any | None = None,
        headers: dict[str, str] | None = None,
        timeout: float = 60.0,
        raw: bool = False,
    ) -> Any:
        data = None
        hdrs = {"Accept": "application/json"}
        if body is not None:
            data = json.dumps(body).encode("utf-8")
            hdrs["Content-Type"] = "application/json"
        if self.token:
            hdrs["Authorization"] = f"Bearer {self.token}"
        elif method not in ("GET", "HEAD"):
            hdrs["x-csrf-token"] = self.csrf_token()
        if headers:
            hdrs.update(headers)
        req = urllib.request.Request(self.url(path), data=data, headers=hdrs, method=method)
        try:
            with self.opener.open(req, timeout=timeout) as resp:
                payload = resp.read()
                if raw:
                    return resp.status, payload, dict(resp.headers)
                if not payload:
                    return None
                ctype = resp.headers.get("Content-Type", "")
                if "json" in ctype:
                    return json.loads(payload.decode("utf-8"))
                return payload.decode("utf-8")
        except urllib.error.HTTPError as e:
            err_body = e.read().decode("utf-8", "replace")
            raise HttpError(e.code, err_body, self.url(path)) from e

    def csrf_token(self) -> str:
        if self.csrf is None:
            data = self.request("GET", "/api/v1/auth/csrf")
            self.csrf = data["token"]
        return self.csrf

    def get(self, path: str, timeout: float = 60.0) -> Any:
        return self.request("GET", path, timeout=timeout)

    def post(self, path: str, body: Any, timeout: float = 60.0) -> Any:
        return self.request("POST", path, body=body, timeout=timeout)

    def mcp(self, method: str, params: Any, timeout: float = 30.0) -> Any:
        headers = {"Content-Type": "application/json"}
        if self.token:
            headers["Authorization"] = f"Bearer {self.token}"
        payload = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
        return self.request("POST", "/mcp", body=payload, headers=headers, timeout=timeout)

    def mcp_call(self, name: str, arguments: dict[str, Any], timeout: float = 30.0) -> Any:
        reply = self.mcp("tools/call", {"name": name, "arguments": arguments}, timeout=timeout)
        if reply.get("error"):
            raise RuntimeError(f"mcp {name}: {reply['error']}")
        result = reply.get("result") or {}
        if result.get("isError"):
            raise RuntimeError(f"mcp {name} tool error: {result}")
        return result.get("structuredContent", result)


def wait_health(client: Client, timeout: float = 60.0) -> None:
    deadline = time.time() + timeout
    last = None
    while time.time() < deadline:
        try:
            body = client.get("/api/v1/health", timeout=2.0)
            if isinstance(body, dict) and body.get("status") == "ok":
                return
            last = body
        except Exception as e:  # noqa: BLE001 — retry until the server is up
            last = e
        time.sleep(0.1)
    raise RuntimeError(f"server did not become healthy: {last}")


def wait_code(log_path: str, timeout: float = 20.0) -> str:
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            text = open(log_path, encoding="utf-8", errors="replace").read()
        except FileNotFoundError:
            text = ""
        match = CODE_RE.search(text)
        if match:
            return match.group(1)
        time.sleep(0.1)
    raise RuntimeError(f"no sign-up code in {log_path}")


def setup_local(args: argparse.Namespace) -> dict[str, str]:
    client = Client(args.url)
    wait_health(client)
    username = args.username
    email = f"{username}@lorx.test"
    password = args.password
    client.post(
        "/api/v1/auth/signup",
        {
            "kind": "personal",
            "name": username,
            "username": username,
            "email": email,
            "password": password,
            "plan": "free",
            "accept_terms": True,
        },
    )
    code = wait_code(args.server_log)
    client.post("/api/v1/auth/verify-email", {"email": email, "code": code})
    client.post(
        "/api/v1/repos",
        {"name": args.repo_name, "visibility": "private"},
    )
    created = client.post(
        "/api/v1/user/tokens",
        {
            "name": "bench",
            "expires_in_days": 7,
            "repo_scope": "all_mine",
            "permissions": {
                "code": "write",
                "runs": "write",
                "change_requests": "write",
            },
        },
    )
    token = created["secret"]
    runner = client.post("/api/v1/user/runners/registration-token", {})
    state = {
        "url": args.url.rstrip("/"),
        "token": token,
        "owner": username,
        "repo": args.repo_name,
        "runner_token": runner["token"],
        "username": username,
    }
    with open(args.state, "w", encoding="utf-8") as f:
        json.dump(state, f)
        f.write("\n")
    os.chmod(args.state, 0o600)
    return state


def load_state(path: str) -> dict[str, str]:
    with open(path, encoding="utf-8") as f:
        return json.load(f)


GIT_IDENT = [
    "-c",
    "user.name=bench",
    "-c",
    "user.email=bench@lorx.test",
]


def git(cwd: str, args: list[str], env: dict[str, str] | None = None) -> None:
    merged = os.environ.copy()
    merged.update(
        {
            "GIT_CONFIG_GLOBAL": "/dev/null",
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_TERMINAL_PROMPT": "0",
        }
    )
    if env:
        merged.update(env)
    proc = subprocess.run(
        ["git", *args], cwd=cwd, env=merged, capture_output=True, text=True
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"git {' '.join(args)} failed ({proc.returncode}):\n{proc.stdout}\n{proc.stderr}"
        )


def write_workflows(repo_dir: str, log_lines: int) -> None:
    actions = os.path.join(repo_dir, ".lorx", "actions")
    os.makedirs(actions, exist_ok=True)
    # Manual-only so a nonce push does not start the jobs; the harness triggers them.
    with open(os.path.join(actions, "hello.yml"), "w", encoding="utf-8") as f:
        f.write("hello:\n  if: event == 'manual'\n  run: echo hello-lorx-bench\n")
    with open(os.path.join(actions, "logs.yml"), "w", encoding="utf-8") as f:
        f.write(
            "logs:\n"
            "  if: event == 'manual'\n"
            "  timeout: 10m\n"
            "  run: |\n"
            f"    i=0; while [ \"$i\" -lt {log_lines} ]; do echo \"bench-line $i\"; i=$((i+1)); done\n"
        )
    with open(os.path.join(repo_dir, "bench.nonce"), "w", encoding="utf-8") as f:
        f.write("0\n")


def remote_url(state: dict[str, str]) -> str:
    return (
        state["url"].replace("://", f"://x:{state['token']}@", 1)
        + f"/{state['owner']}/{state['repo']}.git"
    )


def push_repo(state: dict[str, str], work: str, log_lines: int) -> None:
    repo_dir = os.path.join(work, "repo")
    os.makedirs(repo_dir, exist_ok=True)
    git(repo_dir, ["init", "-qb", "main"])
    write_workflows(repo_dir, log_lines)
    git(repo_dir, ["add", "-A"])
    git(repo_dir, [*GIT_IDENT, "commit", "-qm", "bench workflows"])
    git(repo_dir, ["remote", "add", "origin", remote_url(state)])
    git(repo_dir, ["push", "-q", "origin", "HEAD:main"])


def bust_step_cache(state: dict[str, str], work: str, nonce: int) -> None:
    """Change the checkout so the runner's step cache cannot reuse the last hello/logs job."""
    repo_dir = os.path.join(work, "repo")
    with open(os.path.join(repo_dir, "bench.nonce"), "w", encoding="utf-8") as f:
        f.write(f"{nonce}\n")
    git(repo_dir, ["add", "bench.nonce"])
    git(repo_dir, [*GIT_IDENT, "commit", "-qm", f"bench nonce {nonce}"])
    git(repo_dir, ["push", "-q", "origin", "HEAD:main"])


def wait_run(client: Client, owner: str, repo: str, number: int, timeout: float) -> dict[str, Any]:
    deadline = time.time() + timeout
    last: dict[str, Any] | None = None
    while time.time() < deadline:
        last = client.get(f"/api/v1/repos/{owner}/{repo}/runs/{number}")
        if last.get("status") in ("passed", "failed", "cancelled", "error"):
            return last
        time.sleep(0.05)
    raise RuntimeError(f"run {number} did not finish: {last}")


def first_job_id(detail: dict[str, Any]) -> str:
    jobs = detail.get("jobs") or []
    if not jobs:
        raise RuntimeError(f"run has no jobs: {detail}")
    return jobs[0]["id"]


def trigger(client: Client, owner: str, repo: str, workflow: str) -> dict[str, Any]:
    started = client.post(
        f"/api/v1/repos/{owner}/{repo}/runs",
        {"ref": "main", "workflow": workflow},
    )
    items = started.get("items") or []
    if not items:
        raise RuntimeError(f"no run started: {started}")
    return items[0]


def job_was_cached(detail: dict[str, Any]) -> bool:
    jobs = detail.get("jobs") or []
    if not jobs:
        return False
    job = jobs[0]
    if job.get("status") == "cached":
        return True
    return any(step.get("outcome") == "cached" for step in job.get("steps") or [])


def measure_queue_to_first_log(
    client: Client,
    owner: str,
    repo: str,
    samples: int,
    warmup: int,
    bust: Any | None = None,
) -> list[float]:
    times: list[float] = []
    for i in range(warmup + samples):
        if bust is not None:
            bust()
        t0 = time.perf_counter()
        run = trigger(client, owner, repo, "hello")
        number = run["number"]
        job_id = None
        deadline = time.time() + 60
        observed = None
        while time.time() < deadline:
            detail = client.get(f"/api/v1/repos/{owner}/{repo}/runs/{number}")
            jobs = detail.get("jobs") or []
            if jobs:
                job_id = jobs[0]["id"]
                log = client.get(
                    f"/api/v1/repos/{owner}/{repo}/runs/{number}/jobs/{job_id}/log?limit=1"
                )
                if log.get("lines"):
                    observed = time.perf_counter() - t0
                    break
            time.sleep(0.01)
        if observed is None:
            raise RuntimeError(f"no first log byte for run {number} job {job_id}")
        finished = wait_run(client, owner, repo, number, 60)
        if bust is not None and job_was_cached(finished):
            raise RuntimeError(
                f"hello run {number} was served from the step cache; "
                "queue-to-first-log must time a job that actually ran"
            )
        if i >= warmup:
            times.append(observed * 1000.0)
    return times


def measure_bit_run(bit: str, work: str, samples: int, warmup: int) -> list[float]:
    repo_dir = os.path.join(work, "bit-run")
    os.makedirs(os.path.join(repo_dir, ".lorx", "actions"), exist_ok=True)
    if not os.path.isdir(os.path.join(repo_dir, ".git")):
        git(repo_dir, ["init", "-qb", "main"])
        with open(os.path.join(repo_dir, ".lorx", "actions", "ci.yml"), "w", encoding="utf-8") as f:
            f.write("hello: echo hello-lorx-bench\n")
        git(repo_dir, ["add", "-A"])
        git(
            repo_dir,
            [
                "-c",
                "user.name=bench",
                "-c",
                "user.email=bench@lorx.test",
                "commit",
                "-qm",
                "local bench",
            ],
        )
    env = os.environ.copy()
    env["BIT_NO_UPDATE_CHECK"] = "1"
    env["NO_COLOR"] = "1"
    times: list[float] = []
    for i in range(warmup + samples):
        t0 = time.perf_counter()
        proc = subprocess.run(
            [bit, "run", "--all", "--no-cache"],
            cwd=repo_dir,
            env=env,
            capture_output=True,
            text=True,
        )
        elapsed = (time.perf_counter() - t0) * 1000.0
        if proc.returncode != 0:
            raise RuntimeError(f"bit run failed:\n{proc.stdout}\n{proc.stderr}")
        if i >= warmup:
            times.append(elapsed)
    return times


def read_sse_lines(client: Client, path: str, timeout: float) -> tuple[int, int, float]:
    headers = {"Accept": "text/event-stream"}
    if client.token:
        headers["Authorization"] = f"Bearer {client.token}"
    req = urllib.request.Request(client.url(path), headers=headers, method="GET")
    t0 = time.perf_counter()
    lines = 0
    nbytes = 0
    event = None
    with client.opener.open(req, timeout=timeout) as resp:
        buf = b""
        while True:
            chunk = resp.read(4096)
            if not chunk:
                break
            buf += chunk
            while b"\n" in buf:
                raw, buf = buf.split(b"\n", 1)
                line = raw.decode("utf-8", "replace").rstrip("\r")
                if line.startswith("event:"):
                    event = line[6:].strip()
                elif line.startswith("data:") and event == "lines":
                    payload = json.loads(line[5:].strip() or "{}")
                    for item in payload.get("lines") or []:
                        text = item.get("line") or ""
                        lines += 1
                        nbytes += len(text.encode("utf-8"))
                elif line.startswith("event:") is False and event == "finished" and line == "":
                    elapsed = time.perf_counter() - t0
                    return lines, nbytes, elapsed
                elif line == "":
                    if event == "finished":
                        elapsed = time.perf_counter() - t0
                        return lines, nbytes, elapsed
                    event = None
    elapsed = time.perf_counter() - t0
    return lines, nbytes, elapsed


def page_log(client: Client, owner: str, repo: str, number: int, job_id: str) -> tuple[int, int, float]:
    t0 = time.perf_counter()
    after = 0
    lines = 0
    nbytes = 0
    while True:
        page = client.get(
            f"/api/v1/repos/{owner}/{repo}/runs/{number}/jobs/{job_id}/log?after={after}&limit=5000"
        )
        batch = page.get("lines") or []
        for item in batch:
            text = item.get("line") or ""
            lines += 1
            nbytes += len(text.encode("utf-8"))
            after = item["seq"]
        if page.get("finished") and not batch:
            break
        if page.get("finished") and len(batch) < 5000:
            break
        if not batch:
            time.sleep(0.02)
    elapsed = time.perf_counter() - t0
    return lines, nbytes, elapsed


def measure_log_stream(
    client: Client,
    owner: str,
    repo: str,
    log_lines: int,
    bust: Any | None = None,
) -> dict[str, Any]:
    if bust is not None:
        bust()
    run = trigger(client, owner, repo, "logs")
    number = run["number"]
    deadline = time.time() + 60
    job_id = None
    while time.time() < deadline:
        detail = client.get(f"/api/v1/repos/{owner}/{repo}/runs/{number}")
        jobs = detail.get("jobs") or []
        if jobs and jobs[0].get("status") in ("running", "passed", "failed", "cached"):
            job_id = jobs[0]["id"]
            break
        time.sleep(0.02)
    if job_id is None:
        raise RuntimeError(f"log job never started for run {number}")
    path = f"/api/v1/repos/{owner}/{repo}/runs/{number}/jobs/{job_id}/log/stream"
    try:
        lines, nbytes, elapsed = read_sse_lines(client, path, timeout=300)
        method = "sse"
    except Exception:
        wait_run(client, owner, repo, number, 180)
        lines, nbytes, elapsed = page_log(client, owner, repo, number, job_id)
        method = "paged"
    detail = wait_run(client, owner, repo, number, 180)
    if detail.get("status") != "passed":
        raise RuntimeError(f"log run {number} ended {detail.get('status')}")
    if job_was_cached(detail):
        raise RuntimeError(
            f"log run {number} was served from the step cache; "
            "the throughput job must print the requested lines"
        )
    if lines < log_lines:
        paged_lines, paged_bytes, paged_elapsed = page_log(
            client, owner, repo, number, job_id
        )
        if paged_lines >= log_lines:
            # Stream started late or closed early: time a full paged read instead of
            # mixing a short SSE count with a later page count.
            lines, nbytes, elapsed = paged_lines, paged_bytes, paged_elapsed
            method = "paged"
        else:
            raise RuntimeError(
                f"log run {number} stored {paged_lines} lines, expected at least {log_lines}"
            )
    if lines < log_lines:
        raise RuntimeError(
            f"log run {number} stored {lines} lines, expected at least {log_lines}"
        )
    return {
        "method": method,
        "run": number,
        "job_id": job_id,
        "lines": lines,
        "bytes": nbytes,
        "seconds": elapsed,
        "lines_per_sec": (lines / elapsed) if elapsed > 0 else 0.0,
        "mib_per_sec": ((nbytes / (1024 * 1024)) / elapsed) if elapsed > 0 else 0.0,
    }


def measure_mcp_tail(
    client: Client, owner: str, repo: str, run: int, job_id: str, samples: int, warmup: int
) -> list[float]:
    times: list[float] = []
    args = {"repository": f"{owner}/{repo}", "run": run, "job": job_id, "tail": 1000}
    for i in range(warmup + samples):
        t0 = time.perf_counter()
        body = client.mcp_call("get_run_logs", args)
        elapsed = (time.perf_counter() - t0) * 1000.0
        jobs = body.get("jobs") or []
        if not jobs:
            raise RuntimeError(f"get_run_logs returned no jobs: {body}")
        used = sum(len((line.get("line") or "").encode("utf-8")) for line in jobs[0].get("lines") or [])
        if used > 64 * 1024:
            raise RuntimeError(f"get_run_logs exceeded 64 KiB: {used}")
        if i >= warmup:
            times.append(elapsed)
    return times


def measure_mcp_rtt(
    client: Client, owner: str, repo: str, run: int, samples: int, warmup: int
) -> dict[str, list[float]]:
    repo_slug = f"{owner}/{repo}"
    calls: list[tuple[str, str, Any]] = [
        (
            "initialize",
            "initialize",
            {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "lorx-bench", "version": "0"},
            },
        ),
        ("tools/list", "tools/list", {}),
        ("list_runs", "tools/call", {"name": "list_runs", "arguments": {"repository": repo_slug}}),
        (
            "get_run",
            "tools/call",
            {"name": "get_run", "arguments": {"repository": repo_slug, "run": run}},
        ),
        (
            "get_run_logs",
            "tools/call",
            {
                "name": "get_run_logs",
                "arguments": {"repository": repo_slug, "run": run, "tail": 200},
            },
        ),
    ]
    out: dict[str, list[float]] = {name: [] for name, _, _ in calls}
    for i in range(warmup + samples):
        for name, method, params in calls:
            t0 = time.perf_counter()
            reply = client.mcp(method, params)
            elapsed = (time.perf_counter() - t0) * 1000.0
            if reply.get("error"):
                raise RuntimeError(f"mcp {name}: {reply['error']}")
            if i >= warmup:
                out[name].append(elapsed)
    return out


def md_row(name: str, unit: str, stats: dict[str, float]) -> str:
    return (
        f"| {name} | {unit} | {int(stats['n'])} | {stats['p50']:.3f} | "
        f"{stats['p95']:.3f} | {stats['p99']:.3f} |"
    )


def render_markdown(report: dict[str, Any]) -> str:
    lines = [
        "| Measurement | Unit | n | p50 | p95 | p99 |",
        "|---|---|---:|---:|---:|---:|",
    ]
    q = report["queue_to_first_log_ms"]
    lines.append(md_row("Queue-to-first-log latency", "ms", q))
    b = report["bit_run_ms"]
    lines.append(md_row("Local bit run startup and execution", "ms", b))
    stream = report["log_stream"]
    lines.append(
        f"| Log streaming throughput | lines/s | 1 | {stream['lines_per_sec']:.1f} | "
        f"{stream['lines_per_sec']:.1f} | {stream['lines_per_sec']:.1f} |"
    )
    t = report["mcp_get_run_logs_64kib_ms"]
    lines.append(md_row("MCP get_run_logs 64 KiB tail", "ms", t))
    for name, stats in report["mcp_rtt_ms"].items():
        lines.append(md_row(f"MCP {name} round-trip", "ms", stats))
    return "\n".join(lines) + "\n"


def measure(args: argparse.Namespace) -> dict[str, Any]:
    state = load_state(args.state)
    client = Client(state["url"], token=state["token"])
    wait_health(client)
    owner, repo = state["owner"], state["repo"]
    nonce = 0

    def bust() -> None:
        nonlocal nonce
        nonce += 1
        bust_step_cache(state, args.work, nonce)

    bust_fn = bust if args.push else None
    if args.push:
        push_repo(state, args.work, args.log_lines)
        # Manual-only workflows: the push should not start jobs. Wait out anything that did.
        time.sleep(0.5)
        listed = client.get(f"/api/v1/repos/{owner}/{repo}/runs?limit=20")
        for item in listed.get("items") or []:
            if item.get("status") not in ("passed", "failed", "cancelled", "error"):
                wait_run(client, owner, repo, item["number"], 180)

    samples = args.samples
    warmup = args.warmup
    queue = measure_queue_to_first_log(
        client, owner, repo, samples, warmup, bust=bust_fn
    )
    bit_run = measure_bit_run(args.bit, args.work, samples, warmup)
    stream = measure_log_stream(client, owner, repo, args.log_lines, bust=bust_fn)
    tail = measure_mcp_tail(
        client, owner, repo, stream["run"], stream["job_id"], samples, warmup
    )
    mcp = measure_mcp_rtt(client, owner, repo, stream["run"], samples, warmup)
    report = {
        "url": state["url"],
        "repository": f"{owner}/{repo}",
        "samples": samples,
        "warmup": warmup,
        "log_lines_requested": args.log_lines,
        "queue_to_first_log_ms": summarize(queue),
        "queue_to_first_log_ms_samples": queue,
        "bit_run_ms": summarize(bit_run),
        "bit_run_ms_samples": bit_run,
        "log_stream": stream,
        "mcp_get_run_logs_64kib_ms": summarize(tail),
        "mcp_get_run_logs_64kib_ms_samples": tail,
        "mcp_rtt_ms": {k: summarize(v) for k, v in mcp.items()},
        "mcp_rtt_ms_samples": mcp,
    }
    return report


def parse_args() -> argparse.Namespace:
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)

    s = sub.add_parser("setup-local")
    s.add_argument("--url", required=True)
    s.add_argument("--server-log", required=True)
    s.add_argument("--state", required=True)
    s.add_argument("--username", required=True)
    s.add_argument("--password", required=True)
    s.add_argument("--repo-name", default="bench")

    r = sub.add_parser("write-remote-state")
    r.add_argument("--url", required=True)
    r.add_argument("--token", required=True)
    r.add_argument("--repo", required=True, help="owner/name")
    r.add_argument("--state", required=True)

    m = sub.add_parser("measure")
    m.add_argument("--state", required=True)
    m.add_argument("--work", required=True)
    m.add_argument("--bit", required=True)
    m.add_argument("--samples", type=int, default=20)
    m.add_argument("--warmup", type=int, default=1)
    m.add_argument("--log-lines", type=int, default=50000)
    m.add_argument("--push", action="store_true")
    m.add_argument("--json", dest="json_out")
    m.add_argument("--markdown", dest="md_out")
    return p.parse_args()


def main() -> int:
    args = parse_args()
    if args.cmd == "setup-local":
        setup_local(args)
        return 0
    if args.cmd == "write-remote-state":
        owner, name = args.repo.split("/", 1)
        state = {
            "url": args.url.rstrip("/"),
            "token": args.token,
            "owner": owner,
            "repo": name,
        }
        with open(args.state, "w", encoding="utf-8") as f:
            json.dump(state, f)
            f.write("\n")
        os.chmod(args.state, 0o600)
        return 0
    report = measure(args)
    md = render_markdown(report)
    sys.stdout.write(md)
    if args.json_out:
        with open(args.json_out, "w", encoding="utf-8") as f:
            json.dump(report, f, indent=2)
            f.write("\n")
    if args.md_out:
        with open(args.md_out, "w", encoding="utf-8") as f:
            f.write(md)
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as e:  # noqa: BLE001 — CLI surface
        print(f"bench_e2e.py: {e}", file=sys.stderr)
        log = os.environ.get("LORX_BENCH_SERVER_LOG")
        if log and os.path.isfile(log):
            print(f"--- tail of {log} ---", file=sys.stderr)
            with open(log, encoding="utf-8", errors="replace") as f:
                lines = f.readlines()
            sys.stderr.writelines(lines[-40:])
        raise SystemExit(1)
