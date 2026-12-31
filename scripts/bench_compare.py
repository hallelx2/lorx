#!/usr/bin/env python3
"""Head-to-head CI comparison harness used by scripts/bench-compare.sh.

Stdlib only. Runs selected systems sequentially, writes JSON, Markdown and SVG.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import platform
import shutil
import signal
import socket
import statistics
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import xml.sax.saxutils
from datetime import datetime, timezone
from typing import Any, Callable, Iterable

_SCRIPTS = os.path.dirname(os.path.abspath(__file__))
_ROOT = os.path.dirname(_SCRIPTS)
if _SCRIPTS not in sys.path:
    sys.path.insert(0, _SCRIPTS)

import bench_e2e  # noqa: E402  — reuse the existing Lorx HTTP client and local setup

SCHEMA = "lorx.bench.compare.v1"
SYSTEMS = ("lorx-local", "lorx-remote", "act", "github", "woodpecker")
WORKLOADS = ("noop", "burst-15", "real-build")
METRICS = (
    "queue_to_first_log_ms",
    "execution_ms",
    "wall_ms",
    "log_fetch_ms",
)
COMPARE_DIR = os.path.join(_ROOT, "benches", "compare")
DEFAULT_OUTPUT = os.path.join(COMPARE_DIR, "results")
FINISHED_LORX = ("passed", "failed", "cancelled", "error")
FINISHED_GITHUB = ("completed",)
POLL_S = 0.05


def act_job_line(line: str) -> bool:
    """True for act output scoped to a job (`[workflow/job] ...`).

    act prints CLI banners and warnings before any job starts. Those lines are
    not job logs, so they must not count as the first log line.
    """
    text = line.lstrip()
    return text.startswith("[") and "] " in text


def percentile(samples: list[float], p: float) -> float:
    """Nearest-rank percentile. `samples` need not be sorted."""
    if not samples:
        raise ValueError("no samples")
    ordered = sorted(samples)
    rank = max(1, math.ceil(p / 100.0 * len(ordered)))
    return ordered[rank - 1]


def summarize(samples: list[float]) -> dict[str, float]:
    if not samples:
        return {
            "n": 0.0,
            "min": 0.0,
            "p50": 0.0,
            "p95": 0.0,
            "p99": 0.0,
            "max": 0.0,
            "mean": 0.0,
        }
    return {
        "n": float(len(samples)),
        "min": min(samples),
        "p50": percentile(samples, 50),
        "p95": percentile(samples, 95),
        "p99": percentile(samples, 99),
        "max": max(samples),
        "mean": statistics.fmean(samples),
    }


def machine_metadata() -> dict[str, Any]:
    cpu = platform.processor() or ""
    ram_bytes = 0
    cores = os.cpu_count() or 0
    try:
        with open("/proc/cpuinfo", encoding="utf-8") as f:
            for line in f:
                if line.lower().startswith("model name"):
                    cpu = line.split(":", 1)[1].strip()
                    break
    except OSError:
        pass
    try:
        with open("/proc/meminfo", encoding="utf-8") as f:
            for line in f:
                if line.startswith("MemTotal:"):
                    ram_bytes = int(line.split()[1]) * 1024
                    break
    except OSError:
        pass
    if not cpu:
        cpu = platform.machine()
    return {
        "hostname": socket.gethostname(),
        "cpu": cpu,
        "cores": cores,
        "ram_bytes": ram_bytes,
        "kernel": platform.release(),
        "os": platform.platform(),
        "python": platform.python_version(),
    }


def parse_csv(value: str | None, allowed: Iterable[str], label: str) -> list[str]:
    if value is None or value.strip() == "":
        return []
    items = [part.strip() for part in value.split(",") if part.strip()]
    unknown = [item for item in items if item not in allowed]
    if unknown:
        raise ValueError(f"unknown {label}: {', '.join(unknown)}")
    # Preserve caller order, drop duplicates.
    seen: set[str] = set()
    out: list[str] = []
    for item in items:
        if item not in seen:
            seen.add(item)
            out.append(item)
    return out


def which(name: str) -> str | None:
    return shutil.which(name)


def git_version_ok() -> tuple[bool, str]:
    try:
        proc = subprocess.run(
            ["git", "--version"], capture_output=True, text=True, check=False
        )
    except OSError as e:
        return False, str(e)
    text = (proc.stdout or proc.stderr or "").strip()
    parts = text.split()
    ver = parts[2] if len(parts) >= 3 else "0.0.0"
    nums = ver.split(".")
    try:
        major, minor = int(nums[0]), int(nums[1])
    except (ValueError, IndexError):
        return False, ver
    return (major > 2 or (major == 2 and minor >= 45)), ver


def copy_tree(src: str, dst: str) -> None:
    os.makedirs(dst, exist_ok=True)
    for root, dirs, files in os.walk(src):
        rel = os.path.relpath(root, src)
        target_root = dst if rel == "." else os.path.join(dst, rel)
        os.makedirs(target_root, exist_ok=True)
        dirs[:] = [d for d in dirs if d not in (".git",)]
        for name in files:
            shutil.copy2(os.path.join(root, name), os.path.join(target_root, name))


def write_file(path: str, text: str) -> None:
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def read_file(path: str) -> str:
    with open(path, encoding="utf-8") as f:
        return f.read()


def free_port() -> int:
    sock = socket.socket()
    sock.bind(("127.0.0.1", 0))
    port = sock.getsockname()[1]
    sock.close()
    return port


def empty_sample(error: str) -> dict[str, Any]:
    now = time.time()
    return {
        "ok": False,
        "error": error,
        "queue_to_first_log_ms": None,
        "execution_ms": None,
        "wall_ms": None,
        "log_fetch_ms": None,
        "t_trigger": now,
        "t_first_log": None,
        "t_done": None,
        "t_log_fetch_start": None,
        "t_log_fetch_end": None,
    }


def finish_sample(
    t_trigger: float,
    t_first_log: float,
    t_done: float,
    t_fetch0: float,
    t_fetch1: float,
) -> dict[str, Any]:
    wall = (t_done - t_trigger) * 1000.0
    queue = (t_first_log - t_trigger) * 1000.0
    execution = max(0.0, (t_done - t_first_log) * 1000.0)
    fetch = (t_fetch1 - t_fetch0) * 1000.0
    return {
        "ok": True,
        "error": None,
        "queue_to_first_log_ms": queue,
        "execution_ms": execution,
        "wall_ms": wall,
        "log_fetch_ms": fetch,
        "t_trigger": t_trigger,
        "t_first_log": t_first_log,
        "t_done": t_done,
        "t_log_fetch_start": t_fetch0,
        "t_log_fetch_end": t_fetch1,
    }


class Adapter:
    name = "adapter"

    def setup(self) -> None:
        return None

    def run_once(self, workload: str) -> dict[str, Any]:
        raise NotImplementedError

    def teardown(self) -> None:
        return None


def run_sequential(
    adapters: list[Adapter],
    workloads: list[str],
    runs: int,
    warmup: int,
    log: Callable[[str], None] | None = None,
) -> dict[str, Any]:
    """Run adapters one after another. Never overlap two systems on the host."""
    emit = log or (lambda _msg: None)
    results: dict[str, Any] = {}
    active: list[str] = []

    for adapter in adapters:
        if active:
            raise RuntimeError(
                f"refusing to start {adapter.name} while {active[-1]} is still running"
            )
        emit(f"setup {adapter.name}")
        adapter.setup()
        active.append(adapter.name)
        try:
            system_out: dict[str, Any] = {}
            for workload in workloads:
                emit(f"{adapter.name} {workload}: warmup {warmup}, samples {runs}")
                samples: list[dict[str, Any]] = []
                failures = 0
                for i in range(warmup + runs):
                    sample = adapter.run_once(workload)
                    if i < warmup:
                        continue
                    samples.append(sample)
                    if not sample.get("ok"):
                        failures += 1
                metric_samples: dict[str, list[float]] = {m: [] for m in METRICS}
                for sample in samples:
                    if not sample.get("ok"):
                        continue
                    for metric in METRICS:
                        value = sample.get(metric)
                        if isinstance(value, (int, float)):
                            metric_samples[metric].append(float(value))
                block: dict[str, Any] = {
                    "failures": failures,
                    "samples": samples,
                }
                for metric in METRICS:
                    block[metric] = summarize(metric_samples[metric])
                    block[f"{metric}_samples"] = metric_samples[metric]
                system_out[workload] = block
            results[adapter.name] = system_out
        finally:
            emit(f"teardown {adapter.name}")
            adapter.teardown()
            active.pop()
    return results


def build_report(
    *,
    systems: list[str],
    workloads: list[str],
    runs: int,
    warmup: int,
    results: dict[str, Any],
    timestamp: str,
    machine: dict[str, Any] | None = None,
) -> dict[str, Any]:
    return {
        "schema": SCHEMA,
        "timestamp": timestamp,
        "machine": machine or machine_metadata(),
        "runs": runs,
        "warmup": warmup,
        "systems": systems,
        "workloads": workloads,
        "metrics": list(METRICS),
        "results": results,
        "notes": [
            "Systems ran sequentially on this host.",
            "Percentiles use the nearest-rank method.",
            "Warmup samples are discarded.",
            "No competitor numbers are filled in unless that system actually ran.",
        ],
    }


def render_markdown(report: dict[str, Any]) -> str:
    machine = report.get("machine") or {}
    ram = machine.get("ram_bytes") or 0
    ram_gib = ram / (1024 ** 3) if ram else 0.0
    lines = [
        "# Head-to-head CI comparison",
        "",
        f"- Timestamp: `{report.get('timestamp')}`",
        f"- Host: `{machine.get('hostname', '')}`",
        f"- CPU: {machine.get('cpu', '')} ({machine.get('cores', '?')} cores)",
        f"- RAM: {ram_gib:.1f} GiB" if ram else "- RAM: unknown",
        f"- Kernel: `{machine.get('kernel', '')}`",
        f"- Samples: {report.get('runs')} timed after {report.get('warmup')} warmup",
        f"- Systems: {', '.join(report.get('systems') or [])}",
        f"- Workloads: {', '.join(report.get('workloads') or [])}",
        "",
        "Systems ran sequentially. Percentiles are nearest-rank. Failed samples are counted and omitted from the percentile columns.",
        "",
        "| System | Workload | Metric | n | failures | p50 | p95 | p99 | min | max |",
        "|---|---|---|---:|---:|---:|---:|---:|---:|---:|",
    ]
    results = report.get("results") or {}
    for system in report.get("systems") or results.keys():
        sys_block = results.get(system) or {}
        for workload in report.get("workloads") or sys_block.keys():
            block = sys_block.get(workload) or {}
            failures = int(block.get("failures") or 0)
            for metric in METRICS:
                stats = block.get(metric) or summarize([])
                n = int(stats.get("n") or 0)
                if n == 0:
                    lines.append(
                        f"| {system} | {workload} | {metric} | 0 | {failures} |  |  |  |  |  |"
                    )
                    continue
                lines.append(
                    f"| {system} | {workload} | {metric} | {n} | {failures} | "
                    f"{stats['p50']:.3f} | {stats['p95']:.3f} | {stats['p99']:.3f} | "
                    f"{stats['min']:.3f} | {stats['max']:.3f} |"
                )
    lines.append("")
    return "\n".join(lines)


def _xml(text: Any) -> str:
    return xml.sax.saxutils.escape(str(text), {'"': "&quot;"})


def render_svg(report: dict[str, Any]) -> str:
    """Horizontal bar chart of queue-to-first-log p50 and p95. Pure SVG."""
    rows: list[tuple[str, float, float]] = []
    results = report.get("results") or {}
    for system in report.get("systems") or results.keys():
        sys_block = results.get(system) or {}
        for workload in report.get("workloads") or sys_block.keys():
            stats = (sys_block.get(workload) or {}).get("queue_to_first_log_ms") or {}
            if not stats or int(stats.get("n") or 0) == 0:
                continue
            label = f"{system} / {workload}"
            rows.append((label, float(stats["p50"]), float(stats["p95"])))

    width = 920
    left = 240
    right = 40
    top = 72
    row_h = 36
    bar_h = 10
    height = top + max(1, len(rows)) * row_h + 56
    plot_w = width - left - right
    peak = 1.0
    for _, p50, p95 in rows:
        peak = max(peak, p50, p95)
    peak *= 1.08

    def x_of(value: float) -> float:
        return left + (value / peak) * plot_w

    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
        f'viewBox="0 0 {width} {height}" role="img" '
        f'aria-label="Queue-to-first-log p50 and p95 by system and workload">',
        "<style>",
        "  .bg { fill: #f7f7f4; }",
        "  .title { fill: #1b1b1b; font: 600 18px ui-sans-serif, system-ui, sans-serif; }",
        "  .sub { fill: #444; font: 12px ui-sans-serif, system-ui, sans-serif; }",
        "  .label { fill: #1b1b1b; font: 12px ui-sans-serif, system-ui, sans-serif; }",
        "  .axis { stroke: #888; stroke-width: 1; }",
        "  .p50 { fill: #1f6feb; }",
        "  .p95 { fill: #d97706; }",
        "  .legend { fill: #1b1b1b; font: 12px ui-sans-serif, system-ui, sans-serif; }",
        "  @media (prefers-color-scheme: dark) {",
        "    .bg { fill: #111418; }",
        "    .title, .label, .legend { fill: #f3f4f6; }",
        "    .sub { fill: #c4c8ce; }",
        "    .axis { stroke: #6b7280; }",
        "    .p50 { fill: #58a6ff; }",
        "    .p95 { fill: #f0b429; }",
        "  }",
        "</style>",
        f'<rect class="bg" x="0" y="0" width="{width}" height="{height}"/>',
        '<text class="title" x="24" y="32">Queue-to-first-log latency (ms)</text>',
        '<text class="sub" x="24" y="52">Nearest-rank p50 and p95. Systems ran sequentially.</text>',
        f'<rect class="p50" x="{width - 210}" y="22" width="12" height="12"/>',
        f'<text class="legend" x="{width - 192}" y="32">p50</text>',
        f'<rect class="p95" x="{width - 150}" y="22" width="12" height="12"/>',
        f'<text class="legend" x="{width - 132}" y="32">p95</text>',
        f'<line class="axis" x1="{left}" y1="{top - 8}" x2="{left}" y2="{height - 36}"/>',
        f'<line class="axis" x1="{left}" y1="{height - 36}" x2="{width - right}" y2="{height - 36}"/>',
    ]
    if not rows:
        parts.append(
            f'<text class="sub" x="{left}" y="{top + 20}">No successful queue-to-first-log samples.</text>'
        )
    for i, (label, p50, p95) in enumerate(rows):
        y = top + i * row_h
        parts.append(
            f'<text class="label" x="16" y="{y + 16}">{_xml(label)}</text>'
        )
        w50 = max(1.0, x_of(p50) - left)
        w95 = max(1.0, x_of(p95) - left)
        parts.append(
            f'<rect class="p50" x="{left}" y="{y + 4}" width="{w50:.2f}" height="{bar_h}"/>'
        )
        parts.append(
            f'<rect class="p95" x="{left}" y="{y + 16}" width="{w95:.2f}" height="{bar_h}"/>'
        )
        parts.append(
            f'<text class="sub" x="{left + w95 + 6:.2f}" y="{y + 24}">{p50:.1f} / {p95:.1f}</text>'
        )
    parts.append(
        f'<text class="sub" x="{left}" y="{height - 16}">0</text>'
    )
    parts.append(
        f'<text class="sub" x="{width - right - 48}" y="{height - 16}">{peak:.0f} ms</text>'
    )
    parts.append("</svg>\n")
    return "\n".join(parts)


def write_artifacts(report: dict[str, Any], output_dir: str, stamp: str) -> dict[str, str]:
    os.makedirs(output_dir, exist_ok=True)
    paths = {
        "json": os.path.join(output_dir, f"results-{stamp}.json"),
        "markdown": os.path.join(output_dir, f"summary-{stamp}.md"),
        "svg": os.path.join(output_dir, f"chart-{stamp}.svg"),
    }
    with open(paths["json"], "w", encoding="utf-8") as f:
        json.dump(report, f, indent=2)
        f.write("\n")
    with open(paths["markdown"], "w", encoding="utf-8") as f:
        f.write(render_markdown(report))
    with open(paths["svg"], "w", encoding="utf-8") as f:
        f.write(render_svg(report))
    return paths


def prepare_compare_repo(dest: str, nonce: int = 0) -> None:
    """Lay out a throwaway repository with GitHub, Lorx and Woodpecker workflows."""
    os.makedirs(dest, exist_ok=True)
    fixture_dst = os.path.join(dest, "fixture")
    copy_tree(os.path.join(COMPARE_DIR, "fixture"), fixture_dst)
    gh = os.path.join(dest, ".github", "workflows")
    os.makedirs(gh, exist_ok=True)
    for name in WORKLOADS:
        shutil.copy2(
            os.path.join(COMPARE_DIR, "workflows", f"{name}.yml"),
            os.path.join(gh, f"{name}.yml"),
        )
    lorx = os.path.join(dest, ".lorx", "actions")
    os.makedirs(lorx, exist_ok=True)
    for name in WORKLOADS:
        shutil.copy2(
            os.path.join(COMPARE_DIR, "lorx", f"{name}.yml"),
            os.path.join(lorx, f"{name}.yml"),
        )
    shutil.copy2(
        os.path.join(COMPARE_DIR, "woodpecker.yml"),
        os.path.join(dest, ".woodpecker.yml"),
    )
    wp = os.path.join(dest, ".woodpecker")
    os.makedirs(wp, exist_ok=True)
    for name in WORKLOADS:
        src = os.path.join(COMPARE_DIR, "woodpecker", f"{name}.yml")
        if os.path.isfile(src):
            shutil.copy2(src, os.path.join(wp, f"{name}.yml"))
    write_file(os.path.join(dest, "bench.nonce"), f"{nonce}\n")
    write_file(
        os.path.join(dest, "README.md"),
        "Lorx head-to-head comparison fixture repository.\n",
    )


class ChildProcs:
    def __init__(self) -> None:
        self.procs: list[subprocess.Popen[Any]] = []

    def start(self, args: list[str], **kwargs: Any) -> subprocess.Popen[Any]:
        proc = subprocess.Popen(args, **kwargs)
        self.procs.append(proc)
        return proc

    def stop(self) -> None:
        for proc in self.procs:
            if proc.poll() is None:
                proc.terminate()
        deadline = time.time() + 2
        for proc in self.procs:
            remaining = max(0.05, deadline - time.time())
            try:
                proc.wait(timeout=remaining)
            except subprocess.TimeoutExpired:
                proc.kill()
        for proc in self.procs:
            try:
                proc.wait(timeout=1)
            except subprocess.TimeoutExpired:
                pass
        self.procs.clear()


class LorxAdapter(Adapter):
    def __init__(
        self,
        name: str,
        *,
        url: str,
        token: str,
        owner: str,
        repo: str,
        work: str,
        push: bool,
        state: dict[str, str] | None = None,
    ) -> None:
        self.name = name
        self.url = url.rstrip("/")
        self.token = token
        self.owner = owner
        self.repo = repo
        self.work = work
        self.push = push
        self.state = state or {
            "url": self.url,
            "token": token,
            "owner": owner,
            "repo": repo,
        }
        self.client = bench_e2e.Client(self.url, token=token)
        self.nonce = 0

    def _bust(self) -> None:
        if not self.push:
            return
        self.nonce += 1
        repo_dir = os.path.join(self.work, "repo")
        write_file(os.path.join(repo_dir, "bench.nonce"), f"{self.nonce}\n")
        bench_e2e.git(repo_dir, ["add", "bench.nonce"])
        bench_e2e.git(
            repo_dir, [*bench_e2e.GIT_IDENT, "commit", "-qm", f"bench nonce {self.nonce}"]
        )
        bench_e2e.git(repo_dir, ["push", "-q", "origin", "HEAD:main"])

    def _push_initial(self) -> None:
        repo_dir = os.path.join(self.work, "repo")
        os.makedirs(repo_dir, exist_ok=True)
        if not os.path.isdir(os.path.join(repo_dir, ".git")):
            bench_e2e.git(repo_dir, ["init", "-qb", "main"])
        prepare_compare_repo(repo_dir, 0)
        bench_e2e.git(repo_dir, ["add", "-A"])
        bench_e2e.git(repo_dir, [*bench_e2e.GIT_IDENT, "commit", "-qm", "compare workloads"])
        remotes = subprocess.run(
            ["git", "remote"], cwd=repo_dir, capture_output=True, text=True
        )
        if "origin" not in (remotes.stdout or "").split():
            bench_e2e.git(repo_dir, ["remote", "add", "origin", bench_e2e.remote_url(self.state)])
        if self.name == "lorx-remote":
            # A remote repository may already have history. Build on top of it
            # so the push is a fast-forward and nothing is overwritten.
            fetched = subprocess.run(
                ["git", "fetch", "-q", "origin", "main"],
                cwd=repo_dir,
                capture_output=True,
                text=True,
            )
            if fetched.returncode == 0:
                bench_e2e.git(repo_dir, ["reset", "-q", "--soft", "FETCH_HEAD"])
                bench_e2e.git(
                    repo_dir,
                    [*bench_e2e.GIT_IDENT, "commit", "-qm", "compare workloads", "--allow-empty"],
                )
        bench_e2e.git(repo_dir, ["push", "-q", "-u", "origin", "HEAD:main"])

    def setup(self) -> None:
        bench_e2e.wait_health(self.client)
        if self.push:
            self._push_initial()
            time.sleep(0.4)
            listed = self.client.get(
                f"/api/v1/repos/{self.owner}/{self.repo}/runs?limit=20"
            )
            for item in listed.get("items") or []:
                if item.get("status") not in FINISHED_LORX:
                    bench_e2e.wait_run(
                        self.client, self.owner, self.repo, item["number"], 180
                    )

    def _first_log(self, number: int, deadline: float) -> float | None:
        while time.time() < deadline:
            detail = self.client.get(
                f"/api/v1/repos/{self.owner}/{self.repo}/runs/{number}"
            )
            for job in detail.get("jobs") or []:
                job_id = job.get("id")
                if not job_id:
                    continue
                log = self.client.get(
                    f"/api/v1/repos/{self.owner}/{self.repo}/runs/{number}/jobs/{job_id}/log?limit=1"
                )
                if log.get("lines"):
                    return time.perf_counter()
            time.sleep(POLL_S)
        return None

    def _fetch_logs(self, number: int, detail: dict[str, Any]) -> None:
        jobs = detail.get("jobs") or []
        if not jobs:
            raise RuntimeError(f"run {number} has no jobs")
        job_id = jobs[0]["id"]
        self.client.mcp_call(
            "get_run_logs",
            {
                "repository": f"{self.owner}/{self.repo}",
                "run": number,
                "job": job_id,
                "tail": 200,
            },
        )

    def run_once(self, workload: str) -> dict[str, Any]:
        try:
            self._bust()
            t0 = time.perf_counter()
            wall0 = time.time()
            run = bench_e2e.trigger(self.client, self.owner, self.repo, workload)
            number = run["number"]
            first = self._first_log(number, time.time() + 120)
            if first is None:
                return empty_sample(f"no first log for {self.name} {workload} run {number}")
            detail = bench_e2e.wait_run(
                self.client, self.owner, self.repo, number, 180
            )
            t_done = time.perf_counter()
            if detail.get("status") != "passed":
                return empty_sample(
                    f"{self.name} {workload} run {number} ended {detail.get('status')}"
                )
            t_fetch0 = time.perf_counter()
            self._fetch_logs(number, detail)
            t_fetch1 = time.perf_counter()
            sample = finish_sample(t0, first, t_done, t_fetch0, t_fetch1)
            sample["run"] = number
            sample["t_trigger_unix"] = wall0
            return sample
        except Exception as e:  # noqa: BLE001 — sample failure is recorded
            return empty_sample(str(e))


class LorxLocalAdapter(LorxAdapter):
    def __init__(self, args: argparse.Namespace, work: str) -> None:
        self.args = args
        self.work_root = work
        self.children = ChildProcs()
        self.server_log = os.path.join(work, "server.log")
        super().__init__(
            "lorx-local",
            url="http://127.0.0.1:0",
            token="",
            owner="",
            repo="",
            work=work,
            push=True,
        )

    def setup(self) -> None:
        ok, ver = git_version_ok()
        if not ok:
            raise RuntimeError(f"git {ver} is older than 2.45, which Lorx needs")
        if not which("cargo") and not self.args.skip_build:
            raise RuntimeError("cargo is required to build lorx-local")
        profile = "debug" if self.args.debug else "release"
        bin_dir = os.path.join(_ROOT, "target", profile)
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
                os.path.join(_ROOT, "Cargo.toml"),
            ]
            if profile == "release":
                cmd.insert(2, "--release")
            subprocess.run(cmd, check=True)
        if not os.path.isfile(lorx_bin) or not os.path.isfile(bit_bin):
            raise RuntimeError(f"missing {lorx_bin} or {bit_bin}")

        port = free_port()
        url = f"http://127.0.0.1:{port}"
        data = os.path.join(self.work_root, "data")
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
        log_f = open(self.server_log, "w", encoding="utf-8")
        self.children.start(
            [lorx_bin, "serve", "--data", data, "--listen", f"127.0.0.1:{port}"],
            stdout=log_f,
            stderr=subprocess.STDOUT,
            env=env,
        )
        username = f"cmp{os.getpid()}"
        password = "a sensible passphrase"
        ns = argparse.Namespace(
            url=url,
            server_log=self.server_log,
            state=os.path.join(self.work_root, "state.json"),
            username=username,
            password=password,
            repo_name="compare",
        )
        state = bench_e2e.setup_local(ns)
        runner_env = os.environ.copy()
        home = os.path.join(self.work_root, "home")
        for key, path in (
            ("HOME", home),
            ("XDG_CONFIG_HOME", os.path.join(self.work_root, "config")),
            ("XDG_DATA_HOME", os.path.join(self.work_root, "xdg-data")),
            ("XDG_CACHE_HOME", os.path.join(self.work_root, "cache")),
            ("LORX_RUNNER_CONFIG", os.path.join(self.work_root, "runner.json")),
            ("LORX_RUNNER_DATA", os.path.join(self.work_root, "runner-data")),
        ):
            os.makedirs(path if key != "LORX_RUNNER_CONFIG" else os.path.dirname(path) or path, exist_ok=True)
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
                "compare-runner",
            ],
            check=True,
            env=runner_env,
        )
        slots = str(self.args.lorx_slots or (os.cpu_count() or 1))
        runner_log = open(os.path.join(self.work_root, "runner.log"), "w", encoding="utf-8")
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
        super().setup()

    def teardown(self) -> None:
        self.children.stop()


class ActAdapter(Adapter):
    name = "act"

    def __init__(self, work: str) -> None:
        self.work = work
        self.repo_dir = os.path.join(work, "act-repo")

    def setup(self) -> None:
        if not which("act"):
            raise RuntimeError("act is not on PATH")
        if not which("docker"):
            raise RuntimeError("docker is required for act")
        prepare_compare_repo(self.repo_dir)
        if not os.path.isdir(os.path.join(self.repo_dir, ".git")):
            bench_e2e.git(self.repo_dir, ["init", "-qb", "main"])
            bench_e2e.git(self.repo_dir, ["add", "-A"])
            bench_e2e.git(
                self.repo_dir, [*bench_e2e.GIT_IDENT, "commit", "-qm", "compare workloads"]
            )

    def run_once(self, workload: str) -> dict[str, Any]:
        workflow = os.path.join(".github", "workflows", f"{workload}.yml")
        cmd = [
            "act",
            "workflow_dispatch",
            "-W",
            workflow,
            "--pull=false",
        ]
        try:
            t0 = time.perf_counter()
            proc = subprocess.Popen(
                cmd,
                cwd=self.repo_dir,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
            )
            first = None
            assert proc.stdout is not None
            chunks: list[str] = []
            deadline = time.time() + 300
            while True:
                if time.time() > deadline:
                    proc.kill()
                    return empty_sample(f"act {workload} timed out")
                line = proc.stdout.readline()
                if line:
                    chunks.append(line)
                    if first is None and act_job_line(line):
                        first = time.perf_counter()
                    continue
                if proc.poll() is not None:
                    break
                time.sleep(POLL_S)
            rc = proc.wait()
            t_done = time.perf_counter()
            if first is None:
                first = t_done
            if rc != 0:
                return empty_sample(f"act {workload} exited {rc}: {''.join(chunks)[-400:]}")
            t_fetch0 = time.perf_counter()
            _ = "".join(chunks)
            t_fetch1 = time.perf_counter()
            return finish_sample(t0, first, t_done, t_fetch0, t_fetch1)
        except Exception as e:  # noqa: BLE001
            return empty_sample(str(e))


class GitHubAdapter(Adapter):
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
            "User-Agent": "lorx-bench-compare",
        }

    def _request(
        self, method: str, path: str, body: Any | None = None, timeout: float = 60.0
    ) -> tuple[int, Any, dict[str, str]]:
        data = None if body is None else json.dumps(body).encode("utf-8")
        headers = self._headers()
        if data is not None:
            headers["Content-Type"] = "application/json"
        req = urllib.request.Request(
            self.api + path, data=data, headers=headers, method=method
        )
        try:
            with urllib.request.urlopen(req, timeout=timeout) as resp:
                payload = resp.read()
                parsed: Any
                if not payload:
                    parsed = None
                else:
                    ctype = resp.headers.get("Content-Type", "")
                    if "json" in ctype:
                        parsed = json.loads(payload.decode("utf-8"))
                    else:
                        parsed = payload
                return resp.status, parsed, dict(resp.headers)
        except urllib.error.HTTPError as e:
            err = e.read().decode("utf-8", "replace")
            raise RuntimeError(f"GitHub {e.code} {path}: {err[:400]}") from e

    def setup(self) -> None:
        status, _, _ = self._request("GET", f"/repos/{self.repo}")
        if status != 200:
            raise RuntimeError(f"cannot read GitHub repo {self.repo}")

    def _latest_run(self, workflow: str, after: float) -> dict[str, Any] | None:
        _, body, _ = self._request(
            "GET",
            f"/repos/{self.repo}/actions/workflows/{workflow}.yml/runs?event=workflow_dispatch&per_page=5",
        )
        for item in (body or {}).get("workflow_runs") or []:
            created = item.get("created_at") or ""
            # Keep the newest dispatch; created_at is ISO-8601.
            if created:
                return item
        return None

    def run_once(self, workload: str) -> dict[str, Any]:
        try:
            t0 = time.perf_counter()
            self._request(
                "POST",
                f"/repos/{self.repo}/actions/workflows/{workload}.yml/dispatches",
                {"ref": "main"},
            )
            run = None
            deadline = time.time() + 60
            while time.time() < deadline and run is None:
                run = self._latest_run(workload, t0)
                if run is None:
                    time.sleep(0.4)
            if run is None:
                return empty_sample(f"GitHub did not create a {workload} run")
            run_id = run["id"]
            first = None
            detail = run
            deadline = time.time() + 600
            while time.time() < deadline:
                _, jobs_body, _ = self._request(
                    "GET", f"/repos/{self.repo}/actions/runs/{run_id}/jobs"
                )
                jobs = (jobs_body or {}).get("jobs") or []
                if first is None:
                    for job in jobs:
                        if job.get("started_at") or job.get("status") in (
                            "in_progress",
                            "completed",
                        ):
                            # Fetch logs once a job exists; first non-empty body counts.
                            try:
                                _, logs, _ = self._request(
                                    "GET",
                                    f"/repos/{self.repo}/actions/jobs/{job['id']}/logs",
                                )
                                if logs:
                                    first = time.perf_counter()
                                    break
                            except RuntimeError:
                                pass
                _, detail, _ = self._request(
                    "GET", f"/repos/{self.repo}/actions/runs/{run_id}"
                )
                if (detail or {}).get("status") == "completed":
                    break
                time.sleep(0.4)
            t_done = time.perf_counter()
            if (detail or {}).get("conclusion") != "success":
                return empty_sample(
                    f"GitHub {workload} run {run_id} ended {(detail or {}).get('conclusion')}"
                )
            if first is None:
                first = t_done
            t_fetch0 = time.perf_counter()
            self._request("GET", f"/repos/{self.repo}/actions/runs/{run_id}/logs")
            t_fetch1 = time.perf_counter()
            sample = finish_sample(t0, first, t_done, t_fetch0, t_fetch1)
            sample["run"] = run_id
            return sample
        except Exception as e:  # noqa: BLE001
            return empty_sample(str(e))


class WoodpeckerAdapter(Adapter):
    name = "woodpecker"

    def __init__(self, url: str, token: str, repo: str) -> None:
        self.url = url.rstrip("/")
        self.token = token
        self.repo = repo
        self.repo_id: int | None = None

    def _request(self, method: str, path: str, body: Any | None = None) -> Any:
        data = None if body is None else json.dumps(body).encode("utf-8")
        headers = {
            "Accept": "application/json",
            "Authorization": f"Bearer {self.token}",
        }
        if data is not None:
            headers["Content-Type"] = "application/json"
        req = urllib.request.Request(
            self.url + path, data=data, headers=headers, method=method
        )
        try:
            with urllib.request.urlopen(req, timeout=60) as resp:
                payload = resp.read()
                if not payload:
                    return None
                return json.loads(payload.decode("utf-8"))
        except urllib.error.HTTPError as e:
            err = e.read().decode("utf-8", "replace")
            raise RuntimeError(f"Woodpecker {e.code} {path}: {err[:400]}") from e

    def setup(self) -> None:
        if self.repo.isdigit():
            self.repo_id = int(self.repo)
            return
        repos = self._request("GET", "/api/user/repos?all=true") or []
        if isinstance(repos, dict):
            repos = repos.get("repos") or repos.get("data") or []
        for item in repos:
            full = item.get("full_name") or f"{item.get('owner')}/{item.get('name')}"
            if full == self.repo:
                self.repo_id = int(item["id"])
                return
        raise RuntimeError(f"Woodpecker repo {self.repo} not found")

    def run_once(self, workload: str) -> dict[str, Any]:
        try:
            if self.repo_id is None:
                raise RuntimeError("Woodpecker repo is not resolved")
            # Point the default pipeline at the workload file when the forge checkout
            # contains benches/compare/woodpecker/<workload>.yml copied to .woodpecker/.
            t0 = time.perf_counter()
            created = self._request(
                "POST",
                f"/api/repos/{self.repo_id}/pipelines",
                {"branch": "main"},
            )
            number = (created or {}).get("number") or (created or {}).get("id")
            if number is None:
                return empty_sample(f"Woodpecker did not start a pipeline: {created}")
            first = None
            detail: dict[str, Any] = {}
            deadline = time.time() + 600
            while time.time() < deadline:
                detail = self._request(
                    "GET", f"/api/repos/{self.repo_id}/pipelines/{number}"
                ) or {}
                workflows = detail.get("workflows") or detail.get("procs") or []
                if first is None:
                    for wf in workflows:
                        children = wf.get("children") or wf.get("steps") or [wf]
                        for step in children:
                            sid = step.get("id") or step.get("pid")
                            if sid is None:
                                continue
                            try:
                                logs = self._request(
                                    "GET",
                                    f"/api/repos/{self.repo_id}/logs/{number}/{sid}",
                                )
                                if logs:
                                    first = time.perf_counter()
                                    break
                            except RuntimeError:
                                pass
                        if first is not None:
                            break
                status = (detail.get("status") or "").lower()
                if status in ("success", "failure", "error", "killed", "blocked", "declined"):
                    break
                time.sleep(0.3)
            t_done = time.perf_counter()
            if (detail.get("status") or "").lower() != "success":
                return empty_sample(
                    f"Woodpecker pipeline {number} ended {detail.get('status')}"
                )
            if first is None:
                first = t_done
            t_fetch0 = time.perf_counter()
            workflows = detail.get("workflows") or []
            if workflows:
                children = workflows[0].get("children") or []
                if children:
                    sid = children[0].get("id")
                    if sid is not None:
                        self._request(
                            "GET", f"/api/repos/{self.repo_id}/logs/{number}/{sid}"
                        )
            t_fetch1 = time.perf_counter()
            sample = finish_sample(t0, first, t_done, t_fetch0, t_fetch1)
            sample["run"] = number
            sample["workload"] = workload
            return sample
        except Exception as e:  # noqa: BLE001
            return empty_sample(str(e))


def detect_systems(args: argparse.Namespace) -> list[str]:
    found: list[str] = []
    cargo_ok = which("cargo") is not None or args.skip_build
    git_ok, _ = git_version_ok()
    if cargo_ok and git_ok and which("git"):
        found.append("lorx-local")
    if args.lorx_url and args.lorx_token and args.lorx_repo:
        found.append("lorx-remote")
    if which("act") and which("docker"):
        found.append("act")
    if args.github_repo and args.github_token:
        found.append("github")
    if args.woodpecker_url and args.woodpecker_token and args.woodpecker_repo:
        found.append("woodpecker")
    return found


def build_adapters(
    systems: list[str], args: argparse.Namespace, work: str
) -> list[Adapter]:
    adapters: list[Adapter] = []
    for name in systems:
        if name == "lorx-local":
            adapters.append(LorxLocalAdapter(args, os.path.join(work, "lorx-local")))
        elif name == "lorx-remote":
            if not (args.lorx_url and args.lorx_token and args.lorx_repo):
                raise RuntimeError("lorx-remote requires --lorx-url, --lorx-token and --lorx-repo")
            owner, repo = args.lorx_repo.split("/", 1)
            adapters.append(
                LorxAdapter(
                    "lorx-remote",
                    url=args.lorx_url,
                    token=args.lorx_token,
                    owner=owner,
                    repo=repo,
                    work=os.path.join(work, "lorx-remote"),
                    # Push a nonce commit before each sample, as lorx-local does,
                    # so the server cannot answer from its job cache.
                    push=True,
                )
            )
        elif name == "act":
            adapters.append(ActAdapter(os.path.join(work, "act")))
        elif name == "github":
            if not (args.github_repo and args.github_token):
                raise RuntimeError("github requires --github-repo and --github-token")
            adapters.append(GitHubAdapter(args.github_repo, args.github_token))
        elif name == "woodpecker":
            if not (args.woodpecker_url and args.woodpecker_token and args.woodpecker_repo):
                raise RuntimeError(
                    "woodpecker requires --woodpecker-url, --woodpecker-token and --woodpecker-repo"
                )
            adapters.append(
                WoodpeckerAdapter(
                    args.woodpecker_url, args.woodpecker_token, args.woodpecker_repo
                )
            )
        else:
            raise RuntimeError(f"unknown system {name}")
    return adapters


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    p = argparse.ArgumentParser(
        description="Head-to-head CI comparison harness (Lorx, act, GitHub Actions, Woodpecker)."
    )
    p.add_argument(
        "--systems",
        help="Comma-separated systems: lorx-local,lorx-remote,act,github,woodpecker. "
        "Default: auto-detect configured systems.",
    )
    p.add_argument(
        "--workloads",
        default="noop,burst-15,real-build",
        help="Comma-separated workloads (default: noop,burst-15,real-build)",
    )
    p.add_argument("--runs", type=int, default=20, help="Timed samples after warmup")
    p.add_argument("--quick", action="store_true", help="Use 3 timed samples")
    p.add_argument("--warmup", type=int, default=1, help="Discarded warmup samples")
    p.add_argument("--output-dir", default=DEFAULT_OUTPUT)
    p.add_argument("--lorx-url", default=os.environ.get("LORX_URL"))
    p.add_argument("--lorx-token", default=os.environ.get("LORX_TOKEN"))
    p.add_argument("--lorx-repo", default=os.environ.get("LORX_REPO"))
    p.add_argument("--github-repo", default=os.environ.get("GITHUB_REPOSITORY"))
    p.add_argument(
        "--github-token",
        default=os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN"),
    )
    p.add_argument("--woodpecker-url", default=os.environ.get("WOODPECKER_URL"))
    p.add_argument("--woodpecker-token", default=os.environ.get("WOODPECKER_TOKEN"))
    p.add_argument("--woodpecker-repo", default=os.environ.get("WOODPECKER_REPO"))
    p.add_argument("--lorx-slots", type=int, default=None)
    p.add_argument("--skip-build", action="store_true")
    p.add_argument("--debug", action="store_true")
    return p.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.quick:
        args.runs = 3
    if args.runs < 1:
        raise RuntimeError("--runs must be at least 1")
    workloads = parse_csv(args.workloads, WORKLOADS, "workload") or list(WORKLOADS)
    if args.systems:
        systems = parse_csv(args.systems, SYSTEMS, "system")
    else:
        systems = detect_systems(args)
    if not systems:
        raise RuntimeError(
            "no systems selected or detected; pass --systems or configure a target"
        )

    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    work = tempfile.mkdtemp(prefix="lorx-bench-compare-")
    adapters = build_adapters(systems, args, work)

    def emit(msg: str) -> None:
        print(msg, file=sys.stderr)

    def _cleanup(*_args: Any) -> None:
        for adapter in adapters:
            try:
                adapter.teardown()
            except Exception:
                pass

    signal.signal(signal.SIGINT, lambda *_: sys.exit(130))
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    try:
        results = run_sequential(
            adapters, workloads, args.runs, args.warmup, log=emit
        )
        report = build_report(
            systems=systems,
            workloads=workloads,
            runs=args.runs,
            warmup=args.warmup,
            results=results,
            timestamp=stamp,
        )
        paths = write_artifacts(report, args.output_dir, stamp)
        sys.stdout.write(render_markdown(report))
        print(f"JSON report: {paths['json']}", file=sys.stderr)
        print(f"Markdown report: {paths['markdown']}", file=sys.stderr)
        print(f"SVG chart: {paths['svg']}", file=sys.stderr)
        failed = 0
        for system in systems:
            for workload in workloads:
                failed += int(
                    ((results.get(system) or {}).get(workload) or {}).get("failures") or 0
                )
        return 1 if failed else 0
    finally:
        _cleanup()
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as e:  # noqa: BLE001 — CLI surface
        print(f"bench_compare.py: {e}", file=sys.stderr)
        raise SystemExit(1)
