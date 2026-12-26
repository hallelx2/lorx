# Lorx benchmarks

This document describes the reproducible benchmark suite for Lorx: Criterion microbenchmarks of the actions engine, and an end-to-end harness that times a real server, runner, `bit run`, log streaming and the hosted `/mcp` endpoint.

Numbers in [Baseline results](#baseline-results) are measurements taken on the machine named there. They are not estimates. Re-run the suite on your own hardware before comparing.

## What is measured

### Microbenchmarks (`crates/lorx-actions`)

| Bench | What it times |
|---|---|
| `parse/small` | `parse` on a one-job workflow |
| `parse/medium_10_job_dag` | `parse` on a 10-job DAG with needs, a matrix, env, timeout and an `if` |
| `parse/large_256_matrix` | `parse` on a workflow whose matrix lists 256 values |
| `plan/dag_10_jobs` | `plan` (matrix expansion, filters, topological levels) on that 10-job DAG |
| `plan/matrix_64` | `plan` expanding a 64-way matrix |
| `plan/matrix_256` | `plan` expanding a 256-way matrix (the planner cap) |
| `condition/realistic_contexts` | `if:` evaluation of eight expressions across five event/branch contexts |
| `mask/2_mib`, `mask/4_mib` | Secret masking of multi-megabyte log buffers |

Inputs are fixed templates in `crates/lorx-actions/benches/fixtures.rs`. There is no clock, RNG or filesystem in the microbenchmarks.

### End-to-end (`scripts/bench-e2e.sh`)

| Measurement | Definition |
|---|---|
| Queue-to-first-log latency | Wall time from `POST /api/v1/repos/{owner}/{repo}/runs` until the first log line of the hello job is readable. The local harness pushes a nonce commit first so the runner's step cache cannot skip the job. |
| Local `bit run` | Wall time of `bit run --all --no-cache` on a one-job `echo` workflow in a throwaway git checkout |
| Log streaming throughput | Lines and bytes of a 50 000-line job log, read over `GET …/log/stream` (paged `GET …/log` if the stream cannot finish). The harness fails if the stored log is shorter than the requested line count. |
| MCP `get_run_logs` 64 KiB tail | Round-trip of `tools/call` `get_run_logs` with `tail: 1000` against that finished log (the server caps the reply at 64 KiB) |
| MCP round-trips | `initialize`, `tools/list`, `list_runs`, `get_run`, `get_run_logs` over Streamable HTTP `POST /mcp` |

Latency samples report p50, p95 and p99 by the nearest-rank method. One warmup iteration is discarded before the timed samples.

## How to run

Rust 1.85 or later (edition 2024), git 2.54 or later, `python3`, and a C toolchain for the workspace crates.

### Microbenchmarks

```sh
cargo bench -p lorx-actions
```

A short compile-and-run check:

```sh
cargo bench -p lorx-actions -- --quick
```

Criterion writes its usual reports under `target/criterion/`.

### End-to-end

Local ephemeral server and runner (builds release binaries unless `--skip-build`):

```sh
./scripts/bench-e2e.sh
```

Smoke run (fewer samples, shorter log):

```sh
./scripts/bench-e2e.sh --quick
```

Against a server you already run:

```sh
./scripts/bench-e2e.sh --url https://git.example.com --token "$LORX_TOKEN" --repo owner/name
```

The remote repository must already contain `.lorx/actions/hello.yml` and `.lorx/actions/logs.yml`. The local harness writes:

```yaml
hello:
  if: event == 'manual'
  run: echo hello-lorx-bench
```

and a `logs` job with the same `if`, a 10 minute timeout, and a loop that prints `bench-line 0` … for the requested line count. A runner that can take those jobs must be online. `--url` does not start a server or a runner, and it does not push. Repeated identical jobs on that runner may be served from the step cache; the harness fails the log-throughput measurement if the stored log is shorter than requested. Use a fresh runner data directory, or change the checkout, when you need uncached remote samples.

Reports:

- JSON: `target/bench-e2e.json` (override with `--json`)
- Markdown table: `target/bench-e2e.md` (override with `--markdown`)

The script traps `EXIT`, `INT`, `TERM` and `HUP`, stops the server and runner it started, and removes its temporary directory.

## Head-to-head comparison harness

`scripts/bench-compare.sh` times the same pinned workloads on Lorx, `nektos/act`, Woodpecker CI and GitHub Actions. The orchestrator is `scripts/bench_compare.py` (Python 3 stdlib only). Systems run **sequentially** on one host so they do not contend for CPU.

### Workloads

Pinned under `benches/compare/`:

| Workload | What it isolates |
|---|---|
| `noop` | Queue-to-first-log and startup overhead of a single `echo` step |
| `burst-15` | 15 lightweight matrix jobs, matching public cross-vendor queue-burst comparisons |
| `real-build` | Deterministic POSIX `cksum` build and test of `benches/compare/fixture/` (no network, no language toolchain) |

GitHub Actions and `act` use `benches/compare/workflows/*.yml`. Lorx uses the equivalent files in `benches/compare/lorx/`. Woodpecker uses `benches/compare/woodpecker.yml` and the per-workload files in `benches/compare/woodpecker/`. `benches/compare/woodpecker-compose.yml` is a single-node Woodpecker server and agent for a 4 vCPU VPS (`WOODPECKER_MAX_WORKFLOWS=4`).

Each timed sample records queue-to-first-log latency, execution time, total wall-clock time, and log/API fetch latency (Lorx `/mcp` `get_run_logs`, GitHub REST logs, or the local `act` output already captured). One warmup sample is discarded. Percentiles are nearest-rank p50, p95 and p99.

### 4 vCPU VPS

Use a quiet 4 vCPU Linux VPS with git 2.45 or later, `python3`, and enough RAM for one system at a time. For `lorx-local`, also install Rust and a C toolchain. Close unrelated heavy work.

```sh
# Lorx on this machine (builds release binaries unless --skip-build)
./scripts/bench-compare.sh --systems lorx-local --runs 20

# Smoke
./scripts/bench-compare.sh --systems lorx-local --quick

# act, once `act` and Docker are installed
./scripts/bench-compare.sh --systems lorx-local,act --runs 20

# A Lorx server that already has the comparison repository
./scripts/bench-compare.sh --systems lorx-remote \
  --lorx-url https://git.example.com --lorx-token "$LORX_TOKEN" --lorx-repo owner/name

# GitHub Actions: the target repository must already contain
# .github/workflows/{noop,burst-15,real-build}.yml and fixture/ on main
./scripts/bench-compare.sh --systems github \
  --github-repo owner/name --github-token "$GITHUB_TOKEN"

# Woodpecker: start benches/compare/woodpecker-compose.yml, then
./scripts/bench-compare.sh --systems woodpecker \
  --woodpecker-url http://127.0.0.1:8000 --woodpecker-token "$WOODPECKER_TOKEN" \
  --woodpecker-repo owner/name
```

Omit `--systems` to auto-detect what is installed or configured. `--quick` sets `--runs 3`. `--workloads noop,burst-15,real-build` selects workloads. `--output-dir` defaults to `benches/compare/results`.

Each run writes:

- `results-<timestamp>.json` — raw samples, p50/p95/p99/min/max, failure counts, and machine metadata (CPU, cores, RAM, kernel, hostname, timestamp)
- `summary-<timestamp>.md` — comparison table
- `chart-<timestamp>.svg` — p50 and p95 queue-to-first-log bars

### Fairness rules for a published comparison

- **Same commit.** Every system runs the workflows and fixture from the same git commit of this repository.
- **Sequential.** Do not run two systems at once on the same VPS. The harness already serialises them.
- **Percentiles.** Publish p50, p95 and p99 from the same run, with the sample count. Do not publish the best sample or the mean alone.
- **Raw JSON.** Publish the `results-<timestamp>.json` file with the table. Do not paste competitor numbers that this harness did not measure.
- **Hardware and path.** Record CPU, core count, RAM, kernel, and whether GitHub Actions used hosted runners or the VPS. Local Lorx, `act` and Woodpecker numbers are on the VPS; GitHub-hosted runners are a different machine class and must be labelled as such.
- **No cherry-picking.** If a sample fails, fix the failure and re-run. Do not drop slow samples after the fact.

## Fair comparison

- **Same inputs.** Use the fixtures and workflows in this repository. Do not shorten the log job or drop matrix sizes and still quote these tables.
- **Warm vs cold.** Microbenchmarks follow Criterion’s warmup. End-to-end latency discards one warmup sample, then times a warm server, a warm runner and a warm `bit` binary. A cold start (first process launch, empty page cache, first TLS handshake to a remote host) is a different measurement: report it separately if you care about it.
- **Hardware.** Publish CPU model, core count, RAM, OS, kernel, and whether the machine is a VM. Do not compare a laptop number with a server number without saying so.
- **Build profile.** End-to-end defaults to `--release`. Debug builds are for smoke tests only.
- **Percentiles.** Quote p50, p95 and p99 from the same run, with the sample count. Do not publish the best sample, the mean alone, or a hand-picked subset.
- **No cherry-picking.** If a run fails, fix the failure and re-run. Do not drop slow samples after the fact.
- **Load.** Close unrelated heavy work on the machine. Note if the host is shared.
- **Network.** Local harness numbers are loopback. Remote `--url` numbers include the path to that host; label them as such.

## Baseline results

Measured on this VM. Do not treat these figures as a product SLA.

| | |
|---|---|
| Date | 2026-12-26 |
| CPU | Intel(R) Xeon(R) Processor, 4 cores, 1 thread per core, KVM guest |
| RAM | 15 GiB (`MemTotal` 16387336 kB) |
| OS | Linux 6.12.120+ x86_64 |
| Rust | rustc 1.101.0 |
| Profile | release for end-to-end; Criterion bench profile for microbenchmarks |

### Microbenchmarks

Filled from `cargo bench -p lorx-actions` on this VM. Criterion reports the slope of its linear regression (time per iteration).

| Bench | Time |
|---|---|
| parse/small | 2.173 µs |
| parse/medium_10_job_dag | 75.349 µs |
| parse/large_256_matrix | 120.707 µs |
| plan/dag_10_jobs | 14.824 µs |
| plan/matrix_64 | 34.125 µs |
| plan/matrix_256 | 145.235 µs |
| condition/realistic_contexts | 29.739 µs |
| mask/2_mib | 3.443 ms (580.97 MiB/s) |
| mask/4_mib | 16.240 ms (246.30 MiB/s) |

### End-to-end

Filled from `./scripts/bench-e2e.sh` on this VM (local ephemeral server and runner, loopback).

| Measurement | Unit | n | p50 | p95 | p99 |
|---|---|---:|---:|---:|---:|
| Queue-to-first-log latency | ms | 20 | 322.564 | 368.043 | 376.832 |
| Local bit run startup and execution | ms | 20 | 41.537 | 52.970 | 56.548 |
| Log streaming throughput | lines/s | 1 | 18778.5 | 18778.5 | 18778.5 |
| MCP get_run_logs 64 KiB tail | ms | 20 | 26.304 | 36.847 | 37.941 |
| MCP initialize round-trip | ms | 20 | 2.925 | 4.481 | 5.096 |
| MCP tools/list round-trip | ms | 20 | 3.159 | 3.976 | 4.742 |
| MCP list_runs round-trip | ms | 20 | 5.416 | 11.389 | 13.858 |
| MCP get_run round-trip | ms | 20 | 5.421 | 12.612 | 15.952 |
| MCP get_run_logs round-trip | ms | 20 | 13.544 | 16.757 | 17.278 |

The log-throughput job printed 50 000 `bench-line` lines. The stored log had 50 002 lines (those plus the runner’s start and finish banners), 788 920 bytes, read over SSE in 2.663 s (0.283 MiB/s). Throughput is a single timed stream, so p50/p95/p99 are the same observed rate.
