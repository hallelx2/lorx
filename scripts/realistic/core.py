"""Pure harness logic: spec, translation, parsing, verification, stats, reports.

Stdlib only. Drivers and provisioning live in sibling modules.
"""

from __future__ import annotations

import json
import math
import os
import re
import statistics
import xml.sax.saxutils
from typing import Any, Iterable

SCHEMA = "lorx.bench.realistic.v1"
SHAPES = ("pipeline", "matrix", "monorepo")
PLATFORMS = (
    "lorx",
    "github",
    "act",
    "forgejo",
    "gitlab",
    "woodpecker",
)
SYSTEMS = (
    "lorx-local",
    "lorx-remote",
    "act",
    "forgejo",
    "gitlab",
    "woodpecker",
    "github",
)
CACHE_STATES = ("cold", "warm")
# How each system keeps dependency caches between jobs and runs.
CACHE_SUPPORT = {
    "lorx-local": {
        "enabled": True,
        "mechanism": "Lorx runner cache: directories inside the checkout",
        "paths": "lock.json cache_paths",
    },
    "lorx-remote": {
        "enabled": True,
        "mechanism": "Lorx runner cache: directories inside the checkout",
        "paths": "lock.json cache_paths",
    },
    "act": {
        "enabled": True,
        "mechanism": "actions/cache with a local act cache server and artifact server",
        "paths": "lock.json cache_paths",
    },
    "github": {
        "enabled": True,
        "mechanism": "actions/cache on GitHub-hosted runners",
        "paths": "lock.json cache_paths",
    },
    "forgejo": {
        "enabled": True,
        "mechanism": "actions/cache with the Forgejo runner cache server",
        "paths": "lock.json cache_paths",
    },
    "gitlab": {
        "enabled": True,
        "mechanism": "GitLab cache: paths on the host shell runner",
        "paths": "lock.json cache_paths",
    },
    "woodpecker": {
        "enabled": True,
        "mechanism": (
            "host directory cache; the Woodpecker local backend cannot mount "
            "Docker volumes, so the same cache paths are restored from a host directory"
        ),
        "paths": "lock.json cache_paths",
        "limitation": "local backend has no volume mounts",
    },
}
WOODPECKER_HOST_CACHE = "/var/tmp/lorx-realistic-woodpecker-cache"
# Per-job working copies of the Woodpecker host cache. Same filesystem as the
# host cache so the save-back is a rename.
WOODPECKER_JOB_CACHES = WOODPECKER_HOST_CACHE + ".jobs"


MEMORY_FS_TYPES = frozenset({"tmpfs", "ramfs"})
JOB_TEMP_PREFIX = "lorx-bench-"
# Harness work directories (and anything else that is not a per-job temp dir).
JOB_TEMP_KEEP_PREFIXES = (
    "lorx-bench-realistic-",
    "lorx-bench-compare-",
    "lorx-bench-e2e",
    "lorx-bench-tmp",
)


def mount_fs_type(path: str, mounts_path: str = "/proc/mounts") -> str | None:
    """Filesystem type of the mount that holds `path`, from /proc/mounts."""
    target = os.path.realpath(path)
    best: tuple[int, str] | None = None
    try:
        with open(mounts_path, encoding="utf-8") as f:
            lines = f.read().splitlines()
    except OSError:
        return None
    for line in lines:
        parts = line.split()
        if len(parts) < 3:
            continue
        mount = parts[1].replace("\\040", " ")
        fstype = parts[2]
        if target == mount or target.startswith(mount.rstrip("/") + "/"):
            if best is None or len(mount) > best[0]:
                best = (len(mount), fstype)
    return best[1] if best else None


def has_hidden_segment(path: str) -> bool:
    """True when any component of `path` starts with a dot (".cache", ".bench")."""
    return any(
        part.startswith(".") and part not in (".", "..")
        for part in path.split(os.sep)
    )


def default_job_temp_base(
    *,
    env: dict[str, str] | None = None,
    tmp: str = "/tmp",
    disk_bases: list[str] | None = None,
    mounts_path: str = "/proc/mounts",
) -> str:
    """Where run-job.sh puts per-job temp dirs (TMPDIR_BASE).

    An explicit TMPDIR_BASE wins. Otherwise, when /tmp is a RAM disk (the
    Debian default), use a directory on the root disk so leaked job temp dirs
    cannot fill memory-backed /tmp and fail later cells.

    The fallback must not contain a hidden path segment. Matrix jobs run the
    vendored project from ${TMPDIR_BASE}/lorx-bench-job-*, and Express
    res.sendFile answers 404 for any path with a dot-segment. Under
    ~/.cache the Express suite fails its download/sendFile tests, leaves
    supertest servers open, and mocha (no --exit) never exits, so the CI
    run hangs until the harness timeout.
    """
    environ = os.environ if env is None else env
    explicit = environ.get("TMPDIR_BASE")
    if explicit:
        return explicit
    if mount_fs_type(tmp, mounts_path) not in MEMORY_FS_TYPES:
        return tmp
    if disk_bases is None:
        disk_bases = [
            "/var/tmp/lorx-bench-tmp",
            os.path.join(os.path.expanduser("~"), "lorx-bench-tmp"),
        ]
    for base in disk_bases:
        if has_hidden_segment(os.path.abspath(base)):
            continue
        if mount_fs_type(base, mounts_path) in MEMORY_FS_TYPES:
            continue
        return base
    return tmp


def sweep_job_temps(
    bases: list[str],
    *,
    min_age_s: float = 180.0,
    now: float | None = None,
) -> list[str]:
    """Remove leaked per-job temp dirs older than `min_age_s`.

    run-job.sh creates `lorx-bench-<job>-<matrix>-<pid>` and
    `lorx-bench-job-<...>-<pid>` and never removes them. Only directories with
    the job prefix are touched, never the harness work directories.
    """
    import shutil
    import time

    current = time.time() if now is None else now
    removed: list[str] = []
    seen: set[str] = set()
    for base in bases:
        if not base:
            continue
        real = os.path.realpath(base)
        if real in seen or not os.path.isdir(real):
            continue
        seen.add(real)
        for name in os.listdir(real):
            if not name.startswith(JOB_TEMP_PREFIX):
                continue
            if name.startswith(JOB_TEMP_KEEP_PREFIXES):
                continue
            path = os.path.join(real, name)
            if os.path.islink(path) or not os.path.isdir(path):
                continue
            try:
                age = current - os.stat(path).st_mtime
            except OSError:
                continue
            if age < min_age_s:
                continue
            shutil.rmtree(path, ignore_errors=True)
            if not os.path.exists(path):
                removed.append(path)
    return removed
PRODUCTION_HOSTS = ("git.lorx.space",)
VERIFY_RE = re.compile(
    r"LORX_BENCH_VERIFY\s+"
    r"job=(?P<job>\S+)\s+"
    r"phase=(?P<phase>\S+)\s+"
    r"sha=(?P<sha>[0-9a-f]{40})\s+"
    r"exit=(?P<exit>-?\d+)\s+"
    r"tests_passed=(?P<tests_passed>\d+)\s+"
    r"tests_failed=(?P<tests_failed>\d+)\s+"
    r"tests_skipped=(?P<tests_skipped>\d+)\s+"
    r"artifact_sha256=(?P<artifact_sha256>[0-9a-f]{64}|-)\s+"
    r"skipped=(?P<skipped>[01])"
)

PYTEST_RE = re.compile(
    r"(?:(?P<failed>\d+) failed, )?(?P<passed>\d+) passed"
    r"(?:, (?P<skipped>\d+) skipped)?"
)
MOCHA_PASS_RE = re.compile(r"(?P<passed>\d+)\s+passing")
MOCHA_PEND_RE = re.compile(r"(?P<skipped>\d+)\s+pending")
MOCHA_FAIL_RE = re.compile(r"(?P<failed>\d+)\s+failing")
CARGO_RE = re.compile(
    r"test result: \w+\. (?P<passed>\d+) passed; (?P<failed>\d+) failed; "
    r"(?P<skipped>\d+) ignored"
)
NEXTEST_RE = re.compile(
    r"(?P<ran>\d+) tests run: (?P<passed>\d+) passed"
    r"(?:, (?P<skipped>\d+) skipped)?"
    r"(?:, (?P<failed>\d+) failed)?"
)


class VerifyError(RuntimeError):
    """A sample did not prove the work ran."""


def percentile(samples: list[float], p: float) -> float:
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


def cost_usd(wall_ms: float, hourly_usd: float | None) -> float | None:
    if hourly_usd is None:
        return None
    return (wall_ms / 3_600_000.0) * float(hourly_usd)


def price_for(table: dict[str, Any], system: str) -> float | None:
    hourly = (table or {}).get("hourly_usd") or {}
    value = hourly.get(system)
    if value is None or value == "":
        return None
    return float(value)


def refuse_production_url(url: str) -> None:
    lowered = (url or "").lower()
    for host in PRODUCTION_HOSTS:
        if host in lowered:
            raise ValueError(
                f"refusing to run against production host {host}; "
                "use a local Lorx server"
            )


def load_lock(data: dict[str, Any] | str) -> list[dict[str, Any]]:
    if isinstance(data, str):
        with open(data, encoding="utf-8") as f:
            data = json.load(f)
    workloads = data.get("workloads")
    if not isinstance(workloads, list) or not workloads:
        raise ValueError("lockfile has no workloads")
    out: list[dict[str, Any]] = []
    for item in workloads:
        sha = str(item.get("sha") or "")
        if len(sha) != 40 or any(c not in "0123456789abcdef" for c in sha):
            raise ValueError(f"workload {item.get('id')!r} needs a 40-char git SHA")
        if not item.get("id") or not item.get("language") or not item.get("url"):
            raise ValueError("each workload needs id, language, url and sha")
        out.append(item)
    return out


def workload_spec(workload: dict[str, Any]) -> dict[str, Any]:
    versions = list(workload.get("matrix") or ["default"])
    cache = list(workload.get("cache_paths") or [])
    pipeline_jobs = [
        {
            "name": "lint",
            "phase": "lint",
            "needs": [],
            "cache": cache,
            "timeout": "20m",
        },
        {
            "name": "test",
            "phase": "test",
            "needs": ["lint"],
            "cache": cache,
            "timeout": "20m",
        },
        {
            "name": "build",
            "phase": "build",
            "needs": ["test"],
            "cache": cache,
            "timeout": "20m",
        },
    ]
    matrix_jobs = [
        {
            "name": "test",
            "phase": "test",
            "needs": [],
            "cache": cache,
            "timeout": "20m",
            "matrix": {"version": versions},
        }
    ]
    monorepo_jobs = [
        {
            "name": "app",
            "phase": "test",
            "needs": [],
            "cache": cache,
            "timeout": "20m",
            "paths": ["vendor/**"],
        },
        {
            "name": "sidecar",
            "phase": "sidecar",
            "needs": [],
            "cache": [],
            "timeout": "5m",
            "paths": ["sidecar/**"],
        },
    ]
    return {
        "id": workload["id"],
        "language": workload["language"],
        "sha": workload["sha"],
        "url": workload["url"],
        "tag": workload.get("tag"),
        "artifact": workload.get("artifact"),
        "cache_paths": cache,
        "shapes": {
            "pipeline": {"jobs": pipeline_jobs},
            "matrix": {"jobs": matrix_jobs},
            "monorepo": {"jobs": monorepo_jobs},
        },
    }


def _cmd(job: dict[str, Any]) -> str:
    return f"sh .bench/run-job.sh {job['phase']} {job['name']}"


def translate(spec: dict[str, Any], shape: str, platform: str) -> str:
    if shape not in spec["shapes"]:
        raise ValueError(f"unknown shape {shape}")
    if platform not in PLATFORMS:
        raise ValueError(f"unknown platform {platform}")
    jobs = spec["shapes"][shape]["jobs"]
    if platform == "lorx":
        return _lorx(jobs)
    if platform in ("github", "act", "forgejo"):
        cache_action = (
            "https://data.forgejo.org/actions/cache@v4"
            if platform == "forgejo"
            else "actions/cache@v4"
        )
        # act -self-hosted and the Forgejo host runner start in an empty
        # directory, so those workflows check out as well.
        return _github(
            jobs,
            checkout=True,
            cache_action=cache_action,
            language=spec["language"],
            workload_id=spec["id"],
        )
    if platform == "gitlab":
        return _gitlab(jobs, language=spec["language"], workload_id=spec["id"])
    if platform == "woodpecker":
        return _woodpecker(jobs)
    raise ValueError(f"unknown platform {platform}")


def _lorx(jobs: list[dict[str, Any]]) -> str:
    lines = [
        "# Generated by the realistic CI benchmark harness.",
        "fail_fast: false",
        "",
    ]
    for job in jobs:
        lines.append(f"{job['name']}:")
        if job.get("needs"):
            needs = ", ".join(job["needs"])
            lines.append(f"  needs: [{needs}]")
        if job.get("paths"):
            paths = ", ".join(job["paths"])
            lines.append(f"  paths: [{paths}]")
        if job.get("cache"):
            cache = ", ".join(job["cache"])
            lines.append(f"  cache: [{cache}]")
        if job.get("matrix"):
            lines.append("  matrix:")
            for axis, values in job["matrix"].items():
                rendered = ", ".join(values)
                lines.append(f"    {axis}: [{rendered}]")
        if job.get("timeout"):
            lines.append(f"  timeout: {job['timeout']}")
        lines.append(f"  run: {_cmd(job)}")
        lines.append("")
    return "\n".join(lines)


def _cache_key(language: str, workload_id: str, matrix: bool) -> str:
    key = f"${{{{ runner.os }}}}-{workload_id}-{language}-${{{{ hashFiles('.bench/run-job.sh') }}}}"
    if matrix:
        key += "-${{ matrix.version }}"
    return key


def _github(
    jobs: list[dict[str, Any]],
    *,
    checkout: bool,
    cache_action: str,
    language: str,
    workload_id: str,
) -> str:
    lines = [
        "# Generated by the realistic CI benchmark harness.",
        "name: realistic",
        "on:",
        "  push:",
        "  workflow_dispatch:",
        "jobs:",
    ]
    for job in jobs:
        lines.append(f"  {job['name']}:")
        lines.append("    runs-on: ubuntu-latest")
        if job.get("needs"):
            needs = ", ".join(job["needs"])
            lines.append(f"    needs: [{needs}]")
        if job.get("matrix"):
            lines.append("    strategy:")
            lines.append("      fail-fast: false")
            lines.append("      matrix:")
            for axis, values in job["matrix"].items():
                rendered = ", ".join(json.dumps(v) for v in values)
                lines.append(f"        {axis}: [{rendered}]")
        lines.append("    steps:")
        if checkout:
            lines.append("      - uses: actions/checkout@v4")
        cache_paths = list(job.get("cache") or [])
        if cache_paths:
            lines.append("      - name: cache")
            lines.append(f"        uses: {cache_action}")
            lines.append("        with:")
            lines.append("          path: |")
            matrix = bool(job.get("matrix"))
            for path in cache_paths:
                # Concurrent matrix jobs can share one checkout on act and the
                # Forgejo host runner. Version the restored directory so one
                # entry does not overwrite the other.
                if matrix:
                    lines.append(f"            {path}/${{{{ matrix.version }}}}")
                else:
                    lines.append(f"            {path}")
            lines.append(f"          key: {_cache_key(language, workload_id, matrix)}")
            lines.append("          restore-keys: |")
            lines.append(f"            ${{{{ runner.os }}}}-{workload_id}-{language}-")
        lines.append(f"      - name: {job['phase']}")
        lines.append(f"        run: {_cmd(job)}")
        if job.get("matrix"):
            lines.append("        env:")
            for axis in job["matrix"]:
                lines.append(
                    f"          MATRIX_{axis.upper()}: ${{{{ matrix.{axis} }}}}"
                )
    # Path filters: GitHub has workflow-level paths, not job-level. Job-level
    # filtering is left to the harness verifier via LORX_BENCH paths comments.
    path_jobs = [j for j in jobs if j.get("paths")]
    if path_jobs:
        lines.append("# job paths:")
        for job in path_jobs:
            joined = ",".join(job["paths"])
            lines.append(f"#   {job['name']}: {joined}")
            lines.append(f"  # paths {job['name']}: {joined}")
    lines.append("")
    return "\n".join(lines)


def _gitlab(jobs: list[dict[str, Any]], *, language: str, workload_id: str) -> str:
    stages = []
    for job in jobs:
        stage = job["name"]
        if stage not in stages:
            stages.append(stage)
    lines = [
        "# Generated by the realistic CI benchmark harness.",
        "stages:",
    ]
    for stage in stages:
        lines.append(f"  - {stage}")
    lines.append("")
    for job in jobs:
        lines.append(f"{job['name']}:")
        lines.append(f"  stage: {job['name']}")
        if job.get("needs"):
            lines.append("  needs:")
            for need in job["needs"]:
                lines.append(f"    - {need}")
        if job.get("matrix"):
            lines.append("  parallel:")
            lines.append("    matrix:")
            for axis, values in job["matrix"].items():
                rendered = ", ".join(json.dumps(v) for v in values)
                lines.append(f"      - {axis.upper()}: [{rendered}]")
        if job.get("paths"):
            lines.append("  rules:")
            lines.append("    - changes:")
            for path in job["paths"]:
                lines.append(f"        - {path}")
        if job.get("cache"):
            lines.append("  cache:")
            if job.get("matrix"):
                lines.append(f"    key: {workload_id}-{language}-$VERSION")
            else:
                lines.append(f"    key: {workload_id}-{language}")
            lines.append("    paths:")
            for path in job["cache"]:
                lines.append(f"      - {path}")
        lines.append("  script:")
        lines.append(f"    - {_cmd(job)}")
        lines.append("")
    return "\n".join(lines)


def woodpecker_cache_restore(n: int, host_path: str, checkout_path: str) -> list[str]:
    """Shell commands that copy one host cache path into a private job dir."""
    var = f"LORX_JOB_CACHE_{n}"
    lock = f"{host_path}.lock"
    return [
        f"{var}=$(mktemp -d {WOODPECKER_JOB_CACHES}/job.XXXXXX)",
        f"mkdir -p $(dirname {host_path})",
        (
            f"flock {lock} sh -c 'mkdir -p \"$1\" && cp -a --reflink=auto \"$1\"/. \"$0\"/'"
            f" \"${var}\" {host_path}"
        ),
        f"mkdir -p $(dirname {checkout_path})",
        f"rm -rf {checkout_path}",
        f"ln -s \"${var}\" {checkout_path}",
    ]


def woodpecker_cache_save(n: int, host_path: str) -> list[str]:
    """Shell command that swaps a copy of a finished job dir in as the host cache path.

    The job dir itself stays in place, so the checkout link stays valid for
    other steps sharing the Woodpecker workspace. The driver removes job dirs
    once the pipeline has finished.
    """
    var = f"LORX_JOB_CACHE_{n}"
    lock = f"{host_path}.lock"
    return [
        (
            f"flock {lock} sh -c 'rm -rf \"$1.new\" \"$1.old\" && "
            f"cp -a --reflink=auto \"$0\" \"$1.new\" && "
            f"if [ -e \"$1\" ]; then mv \"$1\" \"$1.old\"; fi && "
            f"mv \"$1.new\" \"$1\" && rm -rf \"$1.old\"' \"${var}\" {host_path}"
        ),
    ]


def _woodpecker(jobs: list[dict[str, Any]]) -> str:
    lines = [
        "# Generated by the realistic CI benchmark harness.",
        "steps:",
    ]
    for job in jobs:
        matrix_values = None
        if job.get("matrix"):
            # One axis.
            axis, values = next(iter(job["matrix"].items()))
            matrix_values = (axis, values)
        names = [job["name"]]
        if matrix_values:
            names = [f"{job['name']}-{v}" for v in matrix_values[1]]
        for i, name in enumerate(names):
            lines.append(f"  - name: {name}")
            lines.append("    image: bash")
            if job.get("needs"):
                deps = ", ".join(job["needs"])
                lines.append(f"    depends_on: [{deps}]")
            if job.get("paths"):
                lines.append("    when:")
                lines.append("      path:")
                for path in job["paths"]:
                    lines.append(f"        - {path}")
            lines.append("    commands:")
            saves: list[str] = []
            if job.get("cache"):
                # Local backend cannot mount volumes. Restore the same cache
                # paths from a host directory the driver wipes on cold samples.
                # Each job works on its own copy so concurrent jobs never share
                # a live target or registry dir, then saves back atomically.
                lines.append(
                    f"      - mkdir -p {WOODPECKER_HOST_CACHE} {WOODPECKER_JOB_CACHES}"
                )
                for n, path in enumerate(job["cache"]):
                    host_path = f"{WOODPECKER_HOST_CACHE}/{path}"
                    checkout_path = path
                    if matrix_values:
                        host_path = f"{host_path}/{matrix_values[1][i]}"
                        checkout_path = f"{path}/{matrix_values[1][i]}"
                    lines.extend(
                        f"      - {c}"
                        for c in woodpecker_cache_restore(n, host_path, checkout_path)
                    )
                    saves.extend(woodpecker_cache_save(n, host_path))
            if matrix_values:
                axis, values = matrix_values
                lines.append(f"      - export MATRIX_{axis.upper()}={values[i]}")
            lines.append(f"      - {_cmd(job)}")
            lines.extend(f"      - {c}" for c in saves)
    lines.append("")
    return "\n".join(lines)


def cache_restore_seen(logs: str) -> bool:
    text = (logs or "").lower()
    return (
        "cache restored" in text
        or "cache hit occurred" in text
        or "successfully restored cache" in text
    )


def parse_verify_line(text: str) -> dict[str, Any] | None:
    match = VERIFY_RE.search(text)
    if not match:
        return None
    rec = match.groupdict()
    rec["exit"] = int(rec["exit"])
    rec["tests_passed"] = int(rec["tests_passed"])
    rec["tests_failed"] = int(rec["tests_failed"])
    rec["tests_skipped"] = int(rec["tests_skipped"])
    rec["skipped"] = int(rec["skipped"])
    return rec


def parse_verify_records(text: str) -> list[dict[str, Any]]:
    records = []
    for line in text.splitlines():
        rec = parse_verify_line(line)
        if rec:
            records.append(rec)
    return records


def parse_test_counts(text: str, language: str) -> dict[str, int]:
    counts = {"passed": 0, "failed": 0, "skipped": 0}
    if language == "python":
        match = None
        for match in PYTEST_RE.finditer(text):
            pass
        if match:
            counts["passed"] = int(match.group("passed") or 0)
            counts["failed"] = int(match.group("failed") or 0)
            counts["skipped"] = int(match.group("skipped") or 0)
        return counts
    if language == "node":
        m = MOCHA_PASS_RE.search(text)
        if m:
            counts["passed"] = int(m.group("passed"))
        m = MOCHA_PEND_RE.search(text)
        if m:
            counts["skipped"] = int(m.group("skipped"))
        m = MOCHA_FAIL_RE.search(text)
        if m:
            counts["failed"] = int(m.group("failed"))
        return counts
    if language == "rust":
        m = NEXTEST_RE.search(text)
        if m:
            counts["passed"] = int(m.group("passed") or 0)
            counts["failed"] = int(m.group("failed") or 0)
            counts["skipped"] = int(m.group("skipped") or 0)
            return counts
        passed = failed = skipped = 0
        found = False
        for m in CARGO_RE.finditer(text):
            found = True
            passed += int(m.group("passed"))
            failed += int(m.group("failed"))
            skipped += int(m.group("skipped"))
        if found:
            counts["passed"] = passed
            counts["failed"] = failed
            counts["skipped"] = skipped
        return counts
    if language == "go":
        passed = failed = skipped = 0
        for line in text.splitlines():
            line = line.strip()
            if not line.startswith("{"):
                continue
            try:
                ev = json.loads(line)
            except json.JSONDecodeError:
                continue
            if not ev.get("Test"):
                continue
            action = ev.get("Action")
            if action == "pass":
                passed += 1
            elif action == "fail":
                failed += 1
            elif action == "skip":
                skipped += 1
        counts["passed"] = passed
        counts["failed"] = failed
        counts["skipped"] = skipped
        return counts
    return counts


def verify_sample(
    *,
    sha: str,
    records: list[dict[str, Any]],
    expected_jobs: list[str],
    job_status: dict[str, str],
    allowed_skips: Iterable[str] | None = None,
) -> None:
    allowed = set(allowed_skips or [])
    by_job = {rec["job"]: rec for rec in records}
    for job, status in job_status.items():
        status_l = (status or "").lower()
        if status_l in ("cached", "skipped", "not_run") and job not in allowed:
            if job not in by_job:
                raise VerifyError(
                    f"job {job} was {status_l} from cache or skipped without a "
                    "LORX_BENCH_VERIFY proof line"
                )
        if status_l in ("failed", "error", "cancelled"):
            raise VerifyError(f"job {job} ended {status_l}")
    for job in expected_jobs:
        rec = by_job.get(job)
        if rec is None:
            raise VerifyError(f"missing LORX_BENCH_VERIFY line for job {job}")
        if rec["sha"] != sha:
            raise VerifyError(
                f"job {job} SHA {rec['sha']} does not match commit {sha}"
            )
        if rec["exit"] != 0:
            raise VerifyError(f"job {job} exit code {rec['exit']}")
        if rec["skipped"]:
            raise VerifyError(f"job {job} reported skipped=1")
        if rec["phase"] in ("test", "sidecar") and rec["tests_passed"] <= 0:
            raise VerifyError(
                f"job {job} reported {rec['tests_passed']} passed tests"
            )
        if rec["phase"] == "build" and rec["artifact_sha256"] in ("-", ""):
            raise VerifyError(f"job {job} produced no artifact hash")


def verify_across_systems(
    per_system: dict[str, list[dict[str, Any]]],
    allowed_one_sided: Iterable[str] | None = None,
) -> None:
    """Require matching test counts and artifact hashes across systems.

    A warm monorepo sample may omit `app` on a platform that honors job path
    filters. That job can still run on a platform without those filters. Jobs
    present on both sides are still compared.
    """
    allowed = set(allowed_one_sided or [])
    gold: dict[str, dict[str, Any]] | None = None
    gold_name = ""
    for system, records in per_system.items():
        by_job = {rec["job"]: rec for rec in records}
        if gold is None:
            gold = by_job
            gold_name = system
            continue
        jobs = set(gold) | set(by_job)
        for job in sorted(jobs):
            a = gold.get(job)
            b = by_job.get(job)
            if a is None or b is None:
                if job in allowed:
                    continue
                raise VerifyError(
                    f"job {job} verify record missing on "
                    f"{gold_name if a is None else system}"
                )
            if a["tests_passed"] != b["tests_passed"]:
                raise VerifyError(
                    f"job {job} test count {a['tests_passed']} on {gold_name} "
                    f"!= {b['tests_passed']} on {system}"
                )
            if a["tests_failed"] != b["tests_failed"] or a["tests_skipped"] != b["tests_skipped"]:
                raise VerifyError(
                    f"job {job} test counts on {gold_name} "
                    f"({a['tests_passed']}/{a['tests_failed']}/{a['tests_skipped']}) "
                    f"!= {system} ({b['tests_passed']}/{b['tests_failed']}/{b['tests_skipped']})"
                )
            if a["exit"] != b["exit"]:
                raise VerifyError(
                    f"job {job} exit {a['exit']} on {gold_name} != {b['exit']} on {system}"
                )
            if a["artifact_sha256"] != b["artifact_sha256"]:
                raise VerifyError(
                    f"job {job} artifact hash {a['artifact_sha256']} on "
                    f"{gold_name} != {b['artifact_sha256']} on {system}"
                )
            # Commit SHAs are checked per sample against the commit that
            # system pushed. Each platform keeps its own repository, so the
            # nonce commits are not the same object across systems.


def _xml(text: Any) -> str:
    return xml.sax.saxutils.escape(str(text), {'"': "&quot;"})


def render_markdown(report: dict[str, Any]) -> str:
    machine = report.get("machine") or {}
    ram = machine.get("ram_bytes") or 0
    ram_gib = ram / (1024 ** 3) if ram else 0.0
    lines = [
        "# Realistic CI comparison",
        "",
        f"- Timestamp: `{report.get('timestamp')}`",
        f"- Host: `{machine.get('hostname', '')}`",
        f"- CPU: {machine.get('cpu', '')} ({machine.get('cores', '?')} cores)",
        f"- RAM: {ram_gib:.1f} GiB" if ram else "- RAM: unknown",
        f"- Kernel: `{machine.get('kernel', '')}`",
        f"- Samples: {report.get('runs')} per cold/warm cell",
        f"- Systems: {', '.join(report.get('systems') or [])}",
        f"- Workloads: {', '.join(report.get('workloads') or [])}",
        f"- Shapes: {', '.join(report.get('shapes') or [])}",
        "",
    ]
    cache_meta = report.get("cache") or {}
    if cache_meta:
        lines.append("Dependency cache:")
        lines.append("")
        for system in report.get("systems") or cache_meta.keys():
            info = cache_meta.get(system) or {}
            enabled = "yes" if info.get("enabled") else "no"
            mechanism = info.get("mechanism") or "unspecified"
            extra = info.get("limitation")
            line = f"- `{system}`: cache {enabled}; {mechanism}"
            if extra:
                line += f" ({extra})"
            lines.append(line)
        lines.append("")
    lines.extend(
        [
            "",
        "Push-to-green wall time. Percentiles are nearest-rank. Cost is wall time times the operator-supplied hourly price; a blank cost means the price table has no rate for that system.",
        "",
        "| System | Cell | n | failures | wall p50 ms | wall p95 ms | cost p50 USD |",
        "|---|---|---:|---:|---:|---:|---:|",
        ]
    )
    results = report.get("results") or {}
    for system in report.get("systems") or results.keys():
        sys_block = results.get(system) or {}
        for cell, block in sys_block.items():
            stats = block.get("wall_ms") or summarize([])
            n = int(stats.get("n") or 0)
            failures = int(block.get("failures") or 0)
            cost = block.get("cost_usd")
            cost_s = "" if cost is None else f"{cost:.6f}"
            if n == 0:
                lines.append(
                    f"| {system} | {cell} | 0 | {failures} |  |  | {cost_s} |"
                )
                continue
            lines.append(
                f"| {system} | {cell} | {n} | {failures} | "
                f"{stats['p50']:.1f} | {stats['p95']:.1f} | {cost_s} |"
            )
    lines.append("")
    return "\n".join(lines)


def render_svg(report: dict[str, Any]) -> str:
    rows: list[tuple[str, float, float]] = []
    results = report.get("results") or {}
    for system in report.get("systems") or results.keys():
        sys_block = results.get(system) or {}
        for cell, block in sys_block.items():
            stats = block.get("wall_ms") or {}
            if not stats or int(stats.get("n") or 0) == 0:
                continue
            rows.append(
                (f"{system} / {cell}", float(stats["p50"]), float(stats["p95"]))
            )
    width = 980
    left = 280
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
        f'aria-label="Push-to-green wall time p50 and p95">',
        "<style>",
        "  .bg { fill: #f7f7f4; }",
        "  .title { fill: #1b1b1b; font: 600 18px ui-sans-serif, system-ui, sans-serif; }",
        "  .sub { fill: #444; font: 12px ui-sans-serif, system-ui, sans-serif; }",
        "  .label { fill: #1b1b1b; font: 12px ui-sans-serif, system-ui, sans-serif; }",
        "  .axis { stroke: #888; stroke-width: 1; }",
        "  .p50 { fill: #1f6feb; }",
        "  .p95 { fill: #d97706; }",
        "  .legend { fill: #1b1b1b; font: 12px ui-sans-serif, system-ui, sans-serif; }",
        "</style>",
        f'<rect class="bg" x="0" y="0" width="{width}" height="{height}"/>',
        '<text class="title" x="24" y="32">Push-to-green wall time (ms)</text>',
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
            f'<text class="sub" x="{left}" y="{top + 20}">No successful wall-time samples.</text>'
        )
    for i, (label, p50, p95) in enumerate(rows):
        y = top + i * row_h
        parts.append(f'<text class="label" x="16" y="{y + 16}">{_xml(label)}</text>')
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
    parts.append(f'<text class="sub" x="{left}" y="{height - 16}">0</text>')
    parts.append(
        f'<text class="sub" x="{width - right - 64}" y="{height - 16}">{peak:.0f} ms</text>'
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
