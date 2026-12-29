# Proposal: automatic test sharding and OS-level speedups

**This document is a proposal.** It describes work Lorx could do later. It is not implemented, and this benchmark pull request does not change the engine or the server.

The realistic suite in `scripts/bench-realistic.sh` measures today's engine: jobs in one run, parallel jobs, and caches between steps. The ideas below are the next measurements, if the owner wants them.

## Automatic test sharding from historical timings

A large suite finishes sooner when independent tests run on several slots at once. Each language already has a splitter:

| Language | Splitter | Unit |
|---|---|---|
| Rust | `cargo nextest run --partition count:M/N` or `--partition hash:M/N` | test binary / test |
| Node (Jest) | `jest --shard=M/N` | test file |
| Python | `pytest-split --splits N --group M` | test |
| Go | one package (or `go test` shard by package list) per job | package |

Lorx could record per-test or per-package durations from finished runs, then emit a matrix whose shards have similar expected time. The planner already expands a matrix; the missing piece is a timing store keyed by repository, workflow, job and test id, plus a shard assignment that stays stable enough for caches.

Suggested rules:

- Keep the unsharded job as the source of truth until timings exist.
- Rebalance when the p95 of the slowest shard exceeds the others by a set ratio.
- Fail the run if any shard is missing, so a skipped shard cannot look green.
- Do not shard a job that names secrets.

## OS-level speedups

These sit under the runner, not in workflow YAML.

- **Copy-on-write warm snapshots.** Keep a prepared checkout and dependency tree on overlayfs or btrfs. A new job mounts a snapshot instead of installing from scratch. The slot checkout Lorx already keeps is the first step; overlay snapshots would make a cold slot cheap.
- **cgroups per shard.** Give each shard a CPU and memory cap so one noisy shard cannot starve the others on a 4 vCPU host.
- **Firecracker snapshots.** Restore a microVM from a memory snapshot with the toolchain already warm. Architecture notes already name this for untrusted forks; the same restore path would cut machine start for trusted shards too.

None of these belong in the current comparison until they are built and measured on the same pinned workloads.
