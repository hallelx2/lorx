#!/usr/bin/env python3
"""Realistic multi-language CI benchmark. Used by scripts/bench-realistic.sh."""

from __future__ import annotations

import argparse
import json
import os
import platform
import shutil
import socket
import sys
import tempfile
import time
from datetime import datetime, timezone
from typing import Any

_SCRIPTS = os.path.dirname(os.path.abspath(__file__))
_ROOT = os.path.dirname(_SCRIPTS)
if _SCRIPTS not in sys.path:
    sys.path.insert(0, _SCRIPTS)

from realistic import core  # noqa: E402
from realistic import drivers  # noqa: E402
from realistic.provision import provision  # noqa: E402

REALISTIC_DIR = os.path.join(_ROOT, "benches", "compare", "realistic")
DEFAULT_OUTPUT = os.path.join(_ROOT, "benches", "compare", "results")
LOCK_PATH = os.path.join(REALISTIC_DIR, "lock.json")
PRICES_PATH = os.path.join(REALISTIC_DIR, "prices.json")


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
    return {
        "hostname": socket.gethostname(),
        "cpu": cpu or platform.machine(),
        "cores": cores,
        "ram_bytes": ram_bytes,
        "kernel": platform.release(),
        "os": platform.platform(),
        "python": platform.python_version(),
    }


def parse_csv(value: str | None) -> list[str]:
    if not value:
        return []
    return [p.strip() for p in value.split(",") if p.strip()]


def expected_jobs(spec: dict[str, Any], shape: str, cache_state: str) -> tuple[list[str], list[str]]:
    jobs = spec["shapes"][shape]["jobs"]
    names: list[str] = []
    skips: list[str] = []
    for job in jobs:
        matrix = job.get("matrix") or {}
        if matrix:
            axis, values = next(iter(matrix.items()))
            for v in values:
                names.append(f"{job['name']} ({axis}={v})")
                names.append(job["name"])
        else:
            names.append(job["name"])
        if shape == "monorepo" and cache_state == "warm" and job["name"] == "app":
            skips.append("app")
    # Unique, preserve order
    seen = set()
    uniq = []
    for n in names:
        if n not in seen:
            seen.add(n)
            uniq.append(n)
    # Verification looks at job names written by run-job.sh, which uses the
    # workflow job name (lint/test/build/app/sidecar), not the matrix instance id.
    base = []
    for job in jobs:
        if job["name"] == "app" and "app" in skips:
            continue
        base.append(job["name"])
    return base, skips


def collect_records(logs: str, repo_dir: str) -> list[dict[str, Any]]:
    records = core.parse_verify_records(logs)
    out_dir = os.path.join(repo_dir, ".bench", "out")
    if os.path.isdir(out_dir):
        for name in os.listdir(out_dir):
            if name.endswith(".verify"):
                with open(os.path.join(out_dir, name), encoding="utf-8") as f:
                    rec = core.parse_verify_line(f.read())
                    if rec:
                        records.append(rec)
    # Dedup by job, last wins
    by_job = {}
    for rec in records:
        by_job[rec["job"]] = rec
    return list(by_job.values())


def build_driver(name: str, args: argparse.Namespace, work: str, forgejo_holder: dict) -> drivers.Driver:
    if name == "lorx-local":
        return drivers.LorxDriver("lorx-local", os.path.join(work, "lorx-local"), args)
    if name == "lorx-remote":
        return drivers.LorxDriver(
            "lorx-remote", os.path.join(work, "lorx-remote"), args, remote=True
        )
    if name == "act":
        return drivers.ActDriver(os.path.join(work, "act"))
    if name == "github":
        if not args.enable_github:
            raise RuntimeError("github is behind --enable-github (account is billing-locked)")
        if not (args.github_repo and args.github_token):
            raise RuntimeError("github needs --github-repo and --github-token")
        return drivers.GitHubDriver(args.github_repo, args.github_token)
    if name == "forgejo":
        d = drivers.ForgejoDriver(os.path.join(work, "forgejo"), REALISTIC_DIR)
        forgejo_holder["driver"] = d
        return d
    if name == "gitlab":
        return drivers.GitLabDriver(os.path.join(work, "gitlab"), REALISTIC_DIR)
    if name == "woodpecker":
        fj = forgejo_holder.get("driver")
        if fj is None:
            fj = drivers.ForgejoDriver(os.path.join(work, "forgejo"), REALISTIC_DIR)
            fj.setup()
            forgejo_holder["driver"] = fj
            forgejo_holder["owned"] = True
        return drivers.WoodpeckerDriver(os.path.join(work, "woodpecker"), REALISTIC_DIR, fj)
    raise RuntimeError(f"unknown system {name}")


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    p = argparse.ArgumentParser(description="Realistic multi-language CI benchmark")
    p.add_argument("--provision", action="store_true", help="Install host packages and exit")
    p.add_argument("--systems", default="", help="Comma-separated systems")
    p.add_argument("--workloads", default="", help="Comma-separated workload ids")
    p.add_argument("--shapes", default="pipeline,matrix,monorepo")
    p.add_argument("--runs", type=int, default=3, help="Samples per cold/warm cell")
    p.add_argument("--quick", action="store_true")
    p.add_argument("--smoke", action="store_true", help="flask pipeline, n=2, lorx-local+act")
    p.add_argument("--output-dir", default=DEFAULT_OUTPUT)
    p.add_argument("--prices", default=PRICES_PATH)
    p.add_argument("--timeout", type=float, default=900.0)
    p.add_argument("--skip-build", action="store_true")
    p.add_argument("--debug", action="store_true")
    p.add_argument("--lorx-slots", type=int, default=None)
    p.add_argument("--lorx-url", default=os.environ.get("LORX_URL"))
    p.add_argument("--lorx-token", default=os.environ.get("LORX_TOKEN"))
    p.add_argument("--lorx-repo", default=os.environ.get("LORX_REPO"))
    p.add_argument("--enable-github", action="store_true")
    p.add_argument("--github-repo", default=os.environ.get("GITHUB_REPOSITORY"))
    p.add_argument(
        "--github-token",
        default=os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN"),
    )
    p.add_argument("--keep-going", action="store_true")
    return p.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.provision:
        provision()
        return 0
    if args.smoke:
        args.systems = args.systems or "lorx-local,act"
        args.workloads = args.workloads or "flask"
        args.shapes = "pipeline"
        args.runs = 2
    if args.quick:
        args.runs = min(args.runs, 2)
    if args.runs < 1:
        raise RuntimeError("--runs must be at least 1")

    workloads = core.load_lock(LOCK_PATH)
    wanted = parse_csv(args.workloads) or [w["id"] for w in workloads]
    by_id = {w["id"]: w for w in workloads}
    unknown = [w for w in wanted if w not in by_id]
    if unknown:
        raise RuntimeError(f"unknown workloads: {', '.join(unknown)}")
    shapes = parse_csv(args.shapes) or list(core.SHAPES)
    for s in shapes:
        if s not in core.SHAPES:
            raise RuntimeError(f"unknown shape {s}")
    systems = parse_csv(args.systems) or ["lorx-local"]
    for s in systems:
        if s not in core.SYSTEMS:
            raise RuntimeError(f"unknown system {s}")
        if s == "github" and not args.enable_github:
            raise RuntimeError("pass --enable-github to run GitHub Actions")

    prices = {}
    if os.path.isfile(args.prices):
        with open(args.prices, encoding="utf-8") as f:
            prices = json.load(f)

    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    work = tempfile.mkdtemp(prefix="lorx-bench-realistic-")
    vendor_root = os.path.join(work, "vendor-src")
    os.makedirs(vendor_root, exist_ok=True)
    print("fetching pinned workloads", file=sys.stderr)
    for wid in wanted:
        w = by_id[wid]
        drivers.fetch_sha(w["url"], w["sha"], os.path.join(vendor_root, wid))

    results: dict[str, Any] = {}
    goldens: dict[str, dict[str, list[dict[str, Any]]]] = {}
    forgejo_holder: dict[str, Any] = {}
    failed = 0

    try:
        for system in systems:
            print(f"setup {system}", file=sys.stderr)
            driver = build_driver(system, args, work, forgejo_holder)
            driver.setup()
            sys_out: dict[str, Any] = {}
            try:
                for wid in wanted:
                    spec = core.workload_spec(by_id[wid])
                    for shape in shapes:
                        repo_dir = os.path.join(work, "repos", system, wid, shape)
                        if os.path.isdir(repo_dir):
                            shutil.rmtree(repo_dir)
                        drivers.layout_repo(
                            repo_dir,
                            spec,
                            shape,
                            os.path.join(vendor_root, wid),
                            REALISTIC_DIR,
                            system=system,
                        )
                        import bench_e2e

                        bench_e2e.git(repo_dir, ["init", "-qb", "main"])
                        sha = drivers.git_commit_all(repo_dir, "bench cold")
                        nonce = 0
                        for cache_state in core.CACHE_STATES:
                            cell = f"{wid}/{shape}/{cache_state}"
                            print(f"{system} {cell}: {args.runs} samples", file=sys.stderr)
                            samples = []
                            failures = 0
                            walls: list[float] = []
                            if cache_state == "cold":
                                driver.wipe_caches()
                            for i in range(args.runs):
                                if cache_state == "warm" or i > 0:
                                    nonce += 1
                                    sha = drivers.small_commit(repo_dir, shape, nonce)
                                if cache_state == "cold" and i > 0:
                                    driver.wipe_caches()
                                try:
                                    raw = driver.run_workflow(
                                        repo_dir, shape, sha, args.timeout
                                    )
                                    records = collect_records(raw.get("logs") or "", repo_dir)
                                    expect, skips = expected_jobs(spec, shape, cache_state)
                                    status = raw.get("jobs") or {
                                        job: ("passed" if raw.get("ok") else "failed")
                                        for job in expect
                                    }
                                    # Map unknown keys onto expected names when the
                                    # driver did not return per-job status.
                                    if not raw.get("jobs"):
                                        status = {
                                            job: ("passed" if raw.get("ok") else "failed")
                                            for job in expect
                                        }
                                    core.verify_sample(
                                        sha=sha,
                                        records=records,
                                        expected_jobs=expect,
                                        job_status=status,
                                        allowed_skips=skips,
                                    )
                                    if not raw.get("ok"):
                                        raise core.VerifyError(
                                            f"{system} {cell} ended {raw.get('status')}"
                                        )
                                    logs = raw.get("logs") or ""
                                    cache_hit = core.cache_restore_seen(logs)
                                    if (
                                        cache_state == "warm"
                                        and system in ("act", "forgejo", "github")
                                        and logs
                                        and not cache_hit
                                    ):
                                        raise core.VerifyError(
                                            f"{system} {cell} warm sample did not "
                                            "restore the dependency cache"
                                        )
                                    sample = {
                                        "ok": True,
                                        "wall_ms": raw["wall_ms"],
                                        "sha": sha,
                                        "records": records,
                                        "job_times": raw.get("job_times") or {},
                                        "run": raw.get("run"),
                                        "cache_hit": cache_hit,
                                    }
                                    walls.append(float(raw["wall_ms"]))
                                    goldens.setdefault(cell, {})[system] = records
                                except Exception as e:  # noqa: BLE001
                                    failures += 1
                                    failed += 1
                                    sample = {
                                        "ok": False,
                                        "error": str(e),
                                        "wall_ms": None,
                                        "sha": sha,
                                    }
                                    print(f"FAIL {system} {cell}: {e}", file=sys.stderr)
                                    if not args.keep_going:
                                        samples.append(sample)
                                        break
                                samples.append(sample)
                            price = core.price_for(prices, system)
                            cost = None
                            if walls and price is not None:
                                cost = core.cost_usd(core.percentile(walls, 50), price)
                            sys_out[cell] = {
                                "failures": failures,
                                "samples": samples,
                                "wall_ms": core.summarize(walls),
                                "cost_usd": cost,
                            }
            finally:
                # Woodpecker reuses the Forgejo started for the forgejo system.
                hold_forgejo = system == "forgejo" and "woodpecker" in systems
                if hold_forgejo:
                    forgejo_holder["driver"] = driver
                    forgejo_holder["owned"] = True
                    print("holding forgejo for woodpecker", file=sys.stderr)
                else:
                    print(f"teardown {system}", file=sys.stderr)
                    driver.teardown()
            results[system] = sys_out

        # Cross-system test-count, exit-code and artifact-hash match.
        if len(systems) > 1:
            for cell, per in goldens.items():
                if all(s in per for s in systems):
                    try:
                        core.verify_across_systems(per)
                    except core.VerifyError as e:
                        failed += 1
                        print(f"FAIL cross-system {cell}: {e}", file=sys.stderr)

        report = {
            "schema": core.SCHEMA,
            "timestamp": stamp,
            "machine": machine_metadata(),
            "runs": args.runs,
            "systems": systems,
            "workloads": wanted,
            "shapes": shapes,
            "prices": prices,
            "results": results,
            "cache": {
                system: dict(core.CACHE_SUPPORT.get(system) or {"enabled": False})
                for system in systems
            },
            "notes": [
                "Systems ran sequentially on this host.",
                "Cold samples start with empty caches; warm samples apply a small commit and re-run.",
                "Cost is omitted when prices.json has a null hourly rate.",
                "No production Lorx host is contacted.",
                "Each system records how it caches dependencies in the cache metadata.",
            ],
        }
        paths = core.write_artifacts(report, args.output_dir, stamp)
        sys.stdout.write(core.render_markdown(report))
        print(f"JSON report: {paths['json']}", file=sys.stderr)
        print(f"Markdown report: {paths['markdown']}", file=sys.stderr)
        print(f"SVG chart: {paths['svg']}", file=sys.stderr)
        return 1 if failed else 0
    finally:
        if forgejo_holder.get("owned") and forgejo_holder.get("driver"):
            try:
                print("teardown forgejo", file=sys.stderr)
                forgejo_holder["driver"].teardown()
            except Exception:
                pass
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as e:  # noqa: BLE001
        print(f"bench_realistic.py: {e}", file=sys.stderr)
        raise SystemExit(1)
