#!/usr/bin/env python3
"""Realistic multi-language CI benchmark. Used by scripts/bench-realistic.sh."""

from __future__ import annotations

import argparse
import json
import os
import platform
import shutil
import signal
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


# Platforms whose generated workflow can skip a job when its paths did not change.
PATH_FILTER_SYSTEMS = frozenset({"lorx-local", "lorx-remote", "gitlab", "woodpecker"})


def expected_jobs(
    spec: dict[str, Any],
    shape: str,
    cache_state: str,
    system: str | None = None,
) -> tuple[list[str], list[str]]:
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
        if (
            shape == "monorepo"
            and cache_state == "warm"
            and job["name"] == "app"
            and (system is None or system in PATH_FILTER_SYSTEMS)
        ):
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


# Lorx's runner removes idle checkouts and caches when free space drops below
# its default --disk-min-free (10G). Leave additional room for parallel builds.
LORX_DISK_MIN_FREE = 10 * 1024**3
LORX_DISK_HEADROOM = 12 * 1024**3


def _device(path: str) -> int:
    return os.stat(path).st_dev


def _lorx_disk_candidates() -> list[str]:
    return ["/var/tmp", os.path.expanduser("~")]


def make_lorx_local_work() -> str:
    """Create Lorx's private data directory on the root disk, never a RAM disk."""
    required = LORX_DISK_MIN_FREE + LORX_DISK_HEADROOM
    candidates = _lorx_disk_candidates()
    root_dev = _device("/")
    problems: list[str] = []
    for base in candidates:
        base = os.path.realpath(base)
        try:
            if core.has_hidden_segment(base):
                problems.append(f"{base}: hidden path segment")
                continue
            if (
                core.mount_fs_type(base) in core.MEMORY_FS_TYPES
                or _device(base) != root_dev
            ):
                problems.append(f"{base}: not on the root disk")
                continue
            free = shutil.disk_usage(base).free
            if free < required:
                problems.append(
                    f"{base}: {free / 1024**3:.1f} GiB free, "
                    f"need {required / 1024**3:.0f} GiB"
                )
                continue
            path = tempfile.mkdtemp(prefix="lorx-bench-realistic-lorx-", dir=base)
        except OSError as e:
            problems.append(f"{base}: {e}")
            continue
        print(
            f"lorx-local data dir: {path} ({free / 1024**3:.1f} GiB free; "
            "runner keeps 10G free)",
            file=sys.stderr,
        )
        return path
    raise RuntimeError(
        "no root-disk directory for Lorx with enough free space: "
        + "; ".join(problems)
    )


def build_driver(name: str, args: argparse.Namespace, work: str, forgejo_holder: dict) -> drivers.Driver:
    if name == "lorx-local":
        lorx_work = make_lorx_local_work()
        try:
            # The outer benchmark cleanup follows this record to remove it.
            os.symlink(lorx_work, os.path.join(work, "lorx-local"))
            return drivers.LorxDriver("lorx-local", lorx_work, args)
        except BaseException:
            shutil.rmtree(lorx_work, ignore_errors=True)
            raise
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
    p.add_argument(
        "--skip-preflight",
        action="store_true",
        help="Skip the cold n=1 preflight that runs before the measured matrix",
    )
    p.add_argument(
        "--resume",
        action="store_true",
        help="Skip cells already recorded as successful in the output directory",
    )
    return p.parse_args(argv)


RESUME_NAME = "realistic-resume.json"
PARTIAL_STAMP = "partial"


def cell_complete(block: dict[str, Any] | None, runs: int) -> bool:
    if not block:
        return False
    samples = block.get("samples") or []
    if len(samples) < runs or int(block.get("failures") or 0) != 0:
        return False
    return all(sample.get("ok") for sample in samples)


def resume_path(output_dir: str) -> str:
    return os.path.join(output_dir, RESUME_NAME)


def load_resume(output_dir: str) -> dict[str, Any]:
    path = resume_path(output_dir)
    if not os.path.isfile(path):
        return {}
    with open(path, encoding="utf-8") as f:
        data = json.load(f)
    return data if isinstance(data, dict) else {}


def log_tail(logs: str, limit: int = 160) -> str:
    lines = (logs or "").splitlines()
    if not lines:
        return ""
    return "\n".join(lines[-limit:])


def build_report(
    *,
    stamp: str,
    args: argparse.Namespace,
    systems: list[str],
    wanted: list[str],
    shapes: list[str],
    prices: dict[str, Any],
    results: dict[str, Any],
    partial: bool,
) -> dict[str, Any]:
    return {
        "schema": core.SCHEMA,
        "timestamp": stamp,
        "machine": machine_metadata(),
        "runs": args.runs,
        "systems": systems,
        "workloads": wanted,
        "shapes": shapes,
        "prices": prices,
        "results": results,
        "partial": partial,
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
            "Rust jobs use the pinned 1.85.0 toolchain with rustfmt and clippy.",
        ],
    }


def flush_report(report: dict[str, Any], output_dir: str, stamp: str) -> dict[str, str]:
    os.makedirs(output_dir, exist_ok=True)
    paths = core.write_artifacts(report, output_dir, stamp)
    with open(resume_path(output_dir), "w", encoding="utf-8") as f:
        json.dump(report, f, indent=2)
        f.write("\n")
    return paths



def configure_job_temp_dirs() -> str:
    """Keep per-job temp dirs off a RAM-backed /tmp and export TMPDIR_BASE."""
    base = core.default_job_temp_base()
    os.makedirs(base, exist_ok=True)
    os.environ["TMPDIR_BASE"] = base
    if base != "/tmp":
        print(f"job temp dirs: TMPDIR_BASE={base}", file=sys.stderr)
    if core.has_hidden_segment(os.path.abspath(base)):
        print(
            f"warning: TMPDIR_BASE={base} has a hidden path segment; "
            "Express sendFile tests return 404 and the node matrix can hang",
            file=sys.stderr,
        )
    removed = core.sweep_job_temps(["/tmp", base])
    if removed:
        print(f"job temp dirs: removed {len(removed)} stale dir(s)", file=sys.stderr)
    return base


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

    configure_job_temp_dirs()

    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")

    run_preflight = not args.smoke and not args.skip_preflight
    if run_preflight:
        preflight_args = argparse.Namespace(**vars(args))
        preflight_args.runs = 1
        preflight_args.keep_going = True
        preflight_args.resume = False
        preflight_args.output_dir = os.path.join(args.output_dir, "preflight")
        print("preflight: cold n=1 for every system, workload and shape", file=sys.stderr)
        code, report = execute_matrix(
            preflight_args,
            systems=systems,
            wanted=wanted,
            shapes=shapes,
            by_id=by_id,
            prices=prices,
            cache_states=("cold",),
            stamp=stamp + "-preflight",
            label="preflight",
        )
        failures = preflight_failures(report)
        if failures or code != 0:
            print("preflight failed:", file=sys.stderr)
            for line in failures:
                print(f"  {line}", file=sys.stderr)
            if not failures:
                print("  cross-system check failed", file=sys.stderr)
            print(
                f"preflight: {len(failures)} failed cell(s); measured matrix not started",
                file=sys.stderr,
            )
            return 1
        print("preflight: all cells passed", file=sys.stderr)

    code, report = execute_matrix(
        args,
        systems=systems,
        wanted=wanted,
        shapes=shapes,
        by_id=by_id,
        prices=prices,
        cache_states=core.CACHE_STATES,
        stamp=stamp,
        label="measure",
    )
    sys.stdout.write(core.render_markdown(report))
    return code


def preflight_failures(report: dict[str, Any]) -> list[str]:
    lines: list[str] = []
    results = report.get("results") or {}
    for system, cells in results.items():
        for cell, block in (cells or {}).items():
            if int((block or {}).get("failures") or 0) == 0 and cell_complete(block, 1):
                continue
            error = ""
            for sample in (block or {}).get("samples") or []:
                if not sample.get("ok"):
                    error = str(sample.get("error") or "failed")
                    break
            lines.append(f"{system} {cell}: {error or 'incomplete'}")
    return lines


def execute_matrix(
    args: argparse.Namespace,
    *,
    systems: list[str],
    wanted: list[str],
    shapes: list[str],
    by_id: dict[str, Any],
    prices: dict[str, Any],
    cache_states: tuple[str, ...],
    stamp: str,
    label: str,
) -> tuple[int, dict[str, Any]]:
    work = tempfile.mkdtemp(prefix="lorx-bench-realistic-")
    vendor_root = os.path.join(work, "vendor-src")
    os.makedirs(vendor_root, exist_ok=True)
    print(f"{label}: fetching pinned workloads", file=sys.stderr)
    for wid in wanted:
        w = by_id[wid]
        drivers.fetch_sha(w["url"], w["sha"], os.path.join(vendor_root, wid))

    results: dict[str, Any] = {}
    if args.resume:
        prior = load_resume(args.output_dir)
        if prior.get("results"):
            results = prior["results"]
            print(f"resume: loaded {resume_path(args.output_dir)}", file=sys.stderr)
    goldens: dict[str, dict[str, list[dict[str, Any]]]] = {}
    forgejo_holder: dict[str, Any] = {}
    failed = 0
    report_holder: dict[str, Any] = {}

    def flush(partial: bool) -> dict[str, Any]:
        report = build_report(
            stamp=stamp,
            args=args,
            systems=systems,
            wanted=wanted,
            shapes=shapes,
            prices=prices,
            results=results,
            partial=partial,
        )
        report_holder["report"] = report
        flush_stamp = PARTIAL_STAMP if partial else stamp
        paths = flush_report(report, args.output_dir, flush_stamp)
        if partial:
            print(f"{label}: wrote partial results {paths['json']}", file=sys.stderr)
        else:
            print(f"JSON report: {paths['json']}", file=sys.stderr)
            print(f"Markdown report: {paths['markdown']}", file=sys.stderr)
            print(f"SVG chart: {paths['svg']}", file=sys.stderr)
        return report

    def _on_signal(signum: int, _frame: Any) -> None:
        print(f"{label}: signal {signum}, flushing partial results", file=sys.stderr)
        try:
            flush(True)
        finally:
            raise SystemExit(128 + signum)

    previous = {}
    for sig in (signal.SIGTERM, signal.SIGHUP, signal.SIGINT):
        previous[sig] = signal.signal(sig, _on_signal)

    try:
        for system in systems:
            sys_out: dict[str, Any] = dict(results.get(system) or {})
            pending = []
            for wid in wanted:
                for shape in shapes:
                    for cache_state in cache_states:
                        cell = f"{wid}/{shape}/{cache_state}"
                        if args.resume and cell_complete(sys_out.get(cell), args.runs):
                            print(f"resume: skip {system} {cell}", file=sys.stderr)
                            continue
                        pending.append((wid, shape, cache_state))
            results[system] = sys_out
            if not pending:
                continue
            print(f"setup {system}", file=sys.stderr)
            driver = build_driver(system, args, work, forgejo_holder)
            driver.setup()
            try:
                current_repo = None
                sha = ""
                nonce = 0
                spec: dict[str, Any] = {}
                for wid, shape, cache_state in pending:
                    repo_key = (wid, shape)
                    if current_repo != repo_key:
                        spec = core.workload_spec(by_id[wid])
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
                        # A force-pushed shape can leave vendor/ and sidecar/
                        # unchanged. Touch those paths so monorepo jobs start.
                        drivers.touch_cold_paths(repo_dir, f"{wid}/{shape}/0")
                        sha = drivers.git_commit_all(repo_dir, "bench cold")
                        nonce = 0
                        current_repo = repo_key
                    else:
                        repo_dir = os.path.join(work, "repos", system, wid, shape)
                    cell = f"{wid}/{shape}/{cache_state}"
                    print(f"{system} {cell}: {args.runs} samples", file=sys.stderr)
                    samples = []
                    failures = 0
                    walls: list[float] = []
                    if cache_state == "cold":
                        driver.wipe_caches()
                    for i in range(args.runs):
                        logs = ""
                        if cache_state == "warm" or i > 0:
                            nonce += 1
                            sha = drivers.small_commit(repo_dir, shape, nonce)
                        if cache_state == "cold" and i > 0:
                            driver.wipe_caches()
                            drivers.touch_cold_paths(repo_dir, f"{wid}/{shape}/{nonce}")
                            sha = drivers.git_commit_all(repo_dir, f"bench cold {nonce}")
                        core.sweep_job_temps(
                            ["/tmp", os.environ.get("TMPDIR_BASE", "/tmp")]
                        )
                        try:
                            raw = driver.run_workflow(
                                repo_dir, shape, sha, args.timeout
                            )
                            logs = raw.get("logs") or ""
                            records = collect_records(logs, repo_dir)
                            expect, skips = expected_jobs(
                                spec, shape, cache_state, system
                            )
                            if raw.get("jobs"):
                                status = raw.get("jobs") or {}
                            else:
                                # act does not return per-job status. A failed
                                # workflow is not evidence that the first job failed.
                                status = {}
                            core.verify_sample(
                                sha=sha,
                                records=records,
                                expected_jobs=expect,
                                job_status=status,
                                allowed_skips=skips,
                            )
                            if not raw.get("ok"):
                                detail = log_tail(logs)
                                raise core.VerifyError(
                                    f"{system} {cell} ended {raw.get('status')}"
                                    + (f"\n{detail}" if detail else "")
                                )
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
                            message = str(e)
                            tail = log_tail(logs)
                            if tail and tail not in message:
                                message = f"{message}\n{tail}"
                            sample = {
                                "ok": False,
                                "error": message,
                                "wall_ms": None,
                                "sha": sha,
                            }
                            print(f"FAIL {system} {cell}: {message}", file=sys.stderr)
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
                    results[system] = sys_out
                    flush(True)
                    if failures and not args.keep_going:
                        break
                if failed and not args.keep_going:
                    break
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
            flush(True)

        # Cross-system test-count, exit-code and artifact-hash match.
        if len(systems) > 1:
            for cell, per in goldens.items():
                if all(s in per for s in systems):
                    try:
                        allowed = (
                            ["app"] if cell.endswith("/monorepo/warm") else None
                        )
                        core.verify_across_systems(per, allowed_one_sided=allowed)
                    except core.VerifyError as e:
                        failed += 1
                        print(f"FAIL cross-system {cell}: {e}", file=sys.stderr)

        report = flush(False)
        return (1 if failed else 0), report
    except BaseException:
        try:
            flush(True)
        except Exception:
            pass
        raise
    finally:
        for sig, handler in previous.items():
            signal.signal(sig, handler)
        if forgejo_holder.get("owned") and forgejo_holder.get("driver"):
            try:
                print("teardown forgejo", file=sys.stderr)
                forgejo_holder["driver"].teardown()
            except Exception:
                pass
        lorx_link = os.path.join(work, "lorx-local")
        if os.path.islink(lorx_link):
            lorx_work = os.readlink(lorx_link)
            runner_log = os.path.join(lorx_work, "runner.log")
            try:
                if os.path.isfile(runner_log):
                    os.makedirs(args.output_dir, exist_ok=True)
                    shutil.copyfile(
                        runner_log,
                        os.path.join(args.output_dir, "lorx-local-runner.log"),
                    )
            except OSError as e:
                print(f"warning: could not save Lorx runner log: {e}", file=sys.stderr)
            shutil.rmtree(lorx_work, ignore_errors=True)
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as e:  # noqa: BLE001
        print(f"bench_realistic.py: {e}", file=sys.stderr)
        raise SystemExit(1)
