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

Each timed sample records queue-to-first-log latency, execution time, total wall-clock time, and log/API fetch latency (Lorx `/mcp` `get_run_logs`, GitHub REST logs, or the local `act` output already captured). For `lorx-local` and `lorx-remote` the harness pushes a nonce commit before each sample (outside the timed window), so no run is answered from the job cache. `lorx-remote` fetches the repository's existing `main` and pushes on top of it. For `act`, the first log is the first job line (`[workflow/job] …`). CLI banners do not count. One warmup sample is discarded. Percentiles are nearest-rank p50, p95 and p99.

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

### Results: 2026-12-29, GCP e2-standard-4

**Measured** with this harness on a fresh, temporary Google Cloud VM that was deleted after the run. Raw samples: [`benches/compare/results/published/2026-12-29-gcp-e2-standard-4/results-20261229T171410Z.json`](../benches/compare/results/published/2026-12-29-gcp-e2-standard-4/results-20261229T171410Z.json). Generated table: [`summary-20261229T171410Z.md`](../benches/compare/results/published/2026-12-29-gcp-e2-standard-4/summary-20261229T171410Z.md). Chart: [`chart-20261229T171410Z.svg`](../benches/compare/results/published/2026-12-29-gcp-e2-standard-4/chart-20261229T171410Z.svg).

| | |
|---|---|
| Date | 2026-12-29 (run started 17:14:10 UTC) |
| Machine | GCP `e2-standard-4`, `europe-west1-b`, KVM guest |
| CPU | Intel(R) Xeon(R) CPU @ 2.20GHz, 4 vCPU |
| RAM | 15.6 GiB |
| OS | Debian 13, Linux 6.12.121+deb13-cloud-amd64 x86_64 |
| Commit | `f93a493` (`bit` 0.1.7 and `lorx` release binaries built from it) |
| act | 0.2.99, Docker 26.1.5, `-P ubuntu-latest=catthehacker/ubuntu:act-latest` (1.67 GB, pre-pulled in 41.1 s before timing) |
| Samples | 20 timed per system and workload after 1 discarded warmup. 0 failures |

Systems:

- **lorx-local**: `lorx serve` and a `bit runner run --slots 4` runner on the VM, over loopback.
- **lorx-remote**: the production server at `https://git.lorx.space` (GCP `europe-west1-b`), with a `bit runner` registered from the benchmark VM in the same zone. Every sample pushes a fresh nonce commit first, so the job cache cannot answer. Log fetch is `/mcp` `get_run_logs` over HTTPS.
- **act**: `nektos/act` on the same VM, Docker runtime.

Times are in milliseconds, nearest-rank percentiles.

| System | Workload | n | failures | queue→first log p50 | queue→first log p95 | wall p50 | wall p95 | wall p99 | log fetch p50 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| lorx-local | noop | 20 | 0 | 312.2 | 325.7 | 315.8 | 329.0 | 332.6 | 3.14 |
| lorx-local | burst-15 | 20 | 0 | 415.5 | 431.9 | 2020 | 2054 | 2058 | 4.02 |
| lorx-local | real-build | 20 | 0 | 321.1 | 326.4 | 324.6 | 330.0 | 339.6 | 3.34 |
| lorx-remote | noop | 20 | 0 | 406.0 | 412.0 | 419.2 | 424.1 | 428.8 | 12.3 |
| lorx-remote | burst-15 | 20 | 0 | 761.4 | 779.5 | 2333 | 2416 | 2417 | 12.7 |
| lorx-remote | real-build | 20 | 0 | 406.9 | 417.7 | 419.1 | 430.1 | 496.2 | 11.9 |
| act | noop | 20 | 0 | 14.3 | 16.9 | 789.9 | 824.9 | 825.9 | 0.01 |
| act | burst-15 | 20 | 0 | 27.8 | 29.2 | 4341 | 4405 | 4457 | 0.03 |
| act | real-build | 20 | 0 | 14.8 | 16.6 | 901.1 | 930.0 | 938.6 | 0.01 |

Reading the table:

- **Use wall time when you compare Lorx with act.** act has no server queue. Its `queue→first log` is the time until act prints its first job line (`[workflow/job] …`), and that line comes before the container starts. Its log fetch is reading output it has already captured. Lorx's `queue→first log` covers trigger, dispatch to the runner, and the first log line coming back through the API.
- On this VM, Lorx finished the whole single-job run (`noop`, `real-build`) in about 0.32 s locally and 0.42 s against production. act took 0.79 to 0.90 s. For the 15-job burst, Lorx took 2.0 s locally and 2.3 s against production. act took 4.3 s.
- Remote minus local is the network and TLS path from the VM to `git.lorx.space`, plus the production server: about 95 to 105 ms at p50 for single jobs.

**Not run in this pass:**

- **GitHub Actions** was not run. The account's Actions is billing-locked, so jobs do not start. See the published baselines below.
- **Woodpecker CI** was not run. `benches/compare/woodpecker-compose.yml` needs a GitHub OAuth app (`WOODPECKER_GITHUB_CLIENT` / `WOODPECKER_GITHUB_SECRET`) and a browser login to get an API token, and neither can be set up without someone at the keyboard.

#### Published baselines (quoted, not measured here)

These numbers come from other people's methods and hardware. Read them as context. Do not put them in the same column as the table above.

| Source | What it measures | Number |
|---|---|---|
| [RunsOn queue benchmark](https://runs-on.com/benchmarks/queue/) (2026-12-18) | Queue time p50, 15-job burst | GitHub-hosted 4 vCPU 3 s, Blacksmith 8 s, Namespace 8 s, Ubicloud 13 s, RunsOn 14 s |
| [fullstack.school: run GitHub Actions locally](https://fullstack.school/run-github-actions-locally/) | `nektos/act` simple fixture test | 3.3 s per run, plus 24.1 s for the first image pull |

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
