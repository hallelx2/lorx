# Realistic CI benchmark results, 30 December 2026

Lorx (rerun) had the lowest p50 in 20 of 24 cells; act was fastest in the other 4. The headline comparison covers Lorx, act, Forgejo and GitLab. Woodpecker is excluded because its driver created two pipelines for each sample, including in bench4.

All runs used one Google Cloud e2-standard-4 VM (4 vCPU, 16 GB RAM) in europe-west1-b, with an 80 GB pd-standard disk and no swap. Systems ran sequentially. Each system ran 24 cells: ripgrep, Express, Flask and Cobra, each as a pipeline, matrix and monorepo, cold and warm. **n=3 measured runs per cell.** Cold runs started with empty caches; warm runs applied a small commit and ran again.

Headline Lorx values come from the full Lorx rerun, which stored Lorx data on the root disk. act, Forgejo and GitLab values come from bench4. Original Lorx results are retained below.

Percentiles use the harness's nearest-rank method over successful runs. With n=3, p50 is the middle value and p95 is the slowest of the three, which is too few samples to characterize tail latency. Costs are compute only at **$0.147431/hour**. Per-run costs exclude disk, preflight, setup and idle time.

## Overview

| System | Fully successful cells | Successful / recorded runs | Failures | Total measured wall time (min) | Total measured cost | Mean cost per successful run |
|---|---|---|---|---|---|---|
| Lorx (rerun) | 24/24 | 72/72 | 0 | 50.5 | $0.124129 | $0.001724 |
| act | 24/24 | 72/72 | 0 | 60.0 | $0.147316 | $0.002046 |
| Forgejo | 24/24 | 72/72 | 0 | 78.1 | $0.192018 | $0.002667 |
| GitLab | 24/24 | 72/72 | 0 | 71.4 | $0.175515 | $0.002438 |

- Against act, Lorx had a lower p50 in 20 cells and a higher p50 in 4.
- Against Forgejo, Lorx had a lower p50 in 23 cells and a higher p50 in 1.
- Against GitLab, Lorx had a lower p50 in 24 cells and a higher p50 in 0.

## Results per cell

Times are p50 / p95 in seconds, n=3.

| Cell | n | Lorx (rerun) | act | Forgejo | GitLab | Fastest p50 |
|---|---|---|---|---|---|---|
| ripgrep/pipeline/cold | 3 | 132.2 / 157.7 | 135.2 / 203.4 | 154.0 / 190.5 | 193.0 / 207.5 | Lorx (rerun) |
| ripgrep/pipeline/warm | 3 | 38.8 / 127.7 | 133.3 / 135.1 | 155.9 / 187.0 | 104.7 / 129.7 | Lorx (rerun) |
| ripgrep/matrix/cold | 3 | 123.2 / 169.9 | 135.4 / 172.3 | 165.9 / 193.5 | 169.9 / 173.6 | Lorx (rerun) |
| ripgrep/matrix/warm | 3 | 130.7 / 270.4 | 132.1 / 149.2 | 156.8 / 158.4 | 186.8 / 204.9 | Lorx (rerun) |
| ripgrep/monorepo/cold | 3 | 62.9 / 65.2 | 70.1 / 70.3 | 81.6 / 113.2 | 90.4 / 103.9 | Lorx (rerun) |
| ripgrep/monorepo/warm | 3 | 0.8 / 0.8 | 65.9 / 68.9 | 77.9 / 78.0 | 5.2 / 6.4 | Lorx (rerun) |
| express/pipeline/cold | 3 | 55.1 / 57.8 | 50.4 / 51.0 | 62.0 / 64.8 | 63.0 / 67.6 | act |
| express/pipeline/warm | 3 | 37.5 / 60.5 | 43.4 / 66.0 | 57.6 / 77.5 | 58.5 / 58.8 | Lorx (rerun) |
| express/matrix/cold | 3 | 28.4 / 28.7 | 29.1 / 29.3 | 55.8 / 57.5 | 54.0 / 55.5 | Lorx (rerun) |
| express/matrix/warm | 3 | 26.2 / 27.4 | 22.9 / 23.0 | 43.5 / 45.2 | 44.3 / 67.4 | act |
| express/monorepo/cold | 3 | 22.9 / 23.2 | 24.4 / 24.4 | 32.7 / 33.6 | 33.6 / 33.7 | Lorx (rerun) |
| express/monorepo/warm | 3 | 0.8 / 1.0 | 17.9 / 17.9 | 25.6 / 27.2 | 4.1 / 6.4 | Lorx (rerun) |
| flask/pipeline/cold | 3 | 33.9 / 34.2 | 38.4 / 38.4 | 52.1 / 52.9 | 50.7 / 53.2 | Lorx (rerun) |
| flask/pipeline/warm | 3 | 33.0 / 33.6 | 38.2 / 38.8 | 50.8 / 51.8 | 49.7 / 49.9 | Lorx (rerun) |
| flask/matrix/cold | 3 | 14.7 / 14.7 | 17.0 / 17.4 | 37.8 / 40.0 | 35.5 / 36.9 | Lorx (rerun) |
| flask/matrix/warm | 3 | 14.3 / 14.7 | 16.3 / 16.3 | 37.6 / 37.7 | 35.3 / 35.5 | Lorx (rerun) |
| flask/monorepo/cold | 3 | 14.0 / 14.2 | 14.8 / 15.0 | 23.7 / 24.1 | 23.5 / 23.8 | Lorx (rerun) |
| flask/monorepo/warm | 3 | 0.8 / 0.8 | 14.6 / 14.6 | 23.5 / 24.0 | 5.1 / 6.2 | Lorx (rerun) |
| cobra/pipeline/cold | 3 | 47.7 / 48.1 | 42.6 / 42.7 | 55.9 / 56.8 | 55.2 / 56.6 | act |
| cobra/pipeline/warm | 3 | 2.9 / 20.6 | 30.1 / 30.1 | 41.6 / 42.1 | 20.4 / 22.6 | Lorx (rerun) |
| cobra/matrix/cold | 3 | 36.9 / 37.2 | 38.7 / 39.3 | 54.7 / 54.8 | 54.2 / 54.7 | Lorx (rerun) |
| cobra/matrix/warm | 3 | 22.8 / 36.0 | 11.8 / 11.9 | 22.6 / 23.7 | 22.8 / 22.8 | act |
| cobra/monorepo/cold | 3 | 20.3 / 20.3 | 22.2 / 22.4 | 32.0 / 32.0 | 32.9 / 33.1 | Lorx (rerun) |
| cobra/monorepo/warm | 3 | 0.8 / 0.8 | 7.6 / 7.6 | 15.7 / 15.7 | 5.1 / 6.2 | Lorx (rerun) |

### Cost per run

USD per run, calculated from each cell's p50 wall time, n=3. The [summary data](realbench-results-2026-12-30.json) also contains costs at p95 and mean costs.

| Cell | Lorx (rerun) | act | Forgejo | GitLab |
|---|---|---|---|---|
| ripgrep/pipeline/cold | $0.005414 | $0.005537 | $0.006308 | $0.007902 |
| ripgrep/pipeline/warm | $0.001589 | $0.005460 | $0.006384 | $0.004286 |
| ripgrep/matrix/cold | $0.005044 | $0.005545 | $0.006795 | $0.006958 |
| ripgrep/matrix/warm | $0.005353 | $0.005408 | $0.006423 | $0.007652 |
| ripgrep/monorepo/cold | $0.002576 | $0.002871 | $0.003343 | $0.003702 |
| ripgrep/monorepo/warm | $0.000033 | $0.002698 | $0.003192 | $0.000212 |
| express/pipeline/cold | $0.002257 | $0.002064 | $0.002541 | $0.002579 |
| express/pipeline/warm | $0.001535 | $0.001778 | $0.002359 | $0.002395 |
| express/matrix/cold | $0.001163 | $0.001192 | $0.002284 | $0.002213 |
| express/matrix/warm | $0.001073 | $0.000938 | $0.001782 | $0.001815 |
| express/monorepo/cold | $0.000936 | $0.000998 | $0.001338 | $0.001375 |
| express/monorepo/warm | $0.000034 | $0.000731 | $0.001047 | $0.000166 |
| flask/pipeline/cold | $0.001388 | $0.001571 | $0.002135 | $0.002076 |
| flask/pipeline/warm | $0.001351 | $0.001565 | $0.002078 | $0.002035 |
| flask/matrix/cold | $0.000602 | $0.000696 | $0.001546 | $0.001453 |
| flask/matrix/warm | $0.000586 | $0.000667 | $0.001541 | $0.001446 |
| flask/monorepo/cold | $0.000574 | $0.000605 | $0.000970 | $0.000963 |
| flask/monorepo/warm | $0.000034 | $0.000598 | $0.000962 | $0.000210 |
| cobra/pipeline/cold | $0.001955 | $0.001744 | $0.002290 | $0.002261 |
| cobra/pipeline/warm | $0.000117 | $0.001231 | $0.001702 | $0.000837 |
| cobra/matrix/cold | $0.001512 | $0.001586 | $0.002239 | $0.002218 |
| cobra/matrix/warm | $0.000932 | $0.000482 | $0.000926 | $0.000935 |
| cobra/monorepo/cold | $0.000829 | $0.000908 | $0.001310 | $0.001347 |
| cobra/monorepo/warm | $0.000034 | $0.000310 | $0.000643 | $0.000211 |

## Where Lorx loses

Times are p50 / p95 in seconds, n=3.

| Cell | Lorx (rerun) | act | Forgejo | GitLab |
|---|---|---|---|---|
| express/pipeline/cold | 55.1 / 57.8 | 50.4 / 51.0 | 62.0 / 64.8 | 63.0 / 67.6 |
| express/matrix/warm | 26.2 / 27.4 | 22.9 / 23.0 | 43.5 / 45.2 | 44.3 / 67.4 |
| cobra/pipeline/cold | 47.7 / 48.1 | 42.6 / 42.7 | 55.9 / 56.8 | 55.2 / 56.6 |
| cobra/matrix/warm | 22.8 / 36.0 | 11.8 / 11.9 | 22.6 / 23.7 | 22.8 / 22.8 |

Lorx had a slower p95 than at least one other headline system in 6 of 24 cells (n=3; each line lists the fastest other system at p95):

- ripgrep/matrix/warm: Lorx 270.4 s; act 149.2 s.
- express/pipeline/cold: Lorx 57.8 s; act 51.0 s.
- express/pipeline/warm: Lorx 60.5 s; GitLab 58.8 s.
- express/matrix/warm: Lorx 27.4 s; act 23.0 s.
- cobra/pipeline/cold: Lorx 48.1 s; act 42.7 s.
- cobra/matrix/warm: Lorx 36.0 s; act 11.9 s.

Lorx's warm cache did not improve every cell. The following Lorx rerun cells had an equal or higher warm p50 than cold p50:

- ripgrep/matrix: 123.2 s cold, 130.7 s warm.

Both ripgrep matrix jobs run the full Rust test suite. Competition for four CPUs and cache copying are likely reasons warm runs did not improve; the cause was not isolated.

### Lorx before and after the cache fix

The original bench4 Lorx run had 113 cache evictions. Its data was on the 7.9 GB /tmp tmpfs, smaller than the runner's 10 GB minimum free-space threshold. The rerun recorded no evictions. Total measured time fell from 54.3 to 50.5 minutes, and warm ripgrep pipeline p50 improved from 130.2 s to 38.8 s. However, the rerun was faster in only 8 of 24 cells and slower in 16. Disk conditions also differed between these runs.

| Cell | Lorx bench4 p50 / p95 (s) | Lorx rerun p50 / p95 (s) | Lorx bench4 p50 cost |
|---|---|---|---|
| ripgrep/pipeline/cold | 130.1 / 135.4 | 132.2 / 157.7 | $0.005328 |
| ripgrep/pipeline/warm | 130.2 / 131.1 | 38.8 / 127.7 | $0.005334 |
| ripgrep/matrix/cold | 124.7 / 166.0 | 123.2 / 169.9 | $0.005105 |
| ripgrep/matrix/warm | 120.3 / 153.6 | 130.7 / 270.4 | $0.004926 |
| ripgrep/monorepo/cold | 62.3 / 63.8 | 62.9 / 65.2 | $0.002550 |
| ripgrep/monorepo/warm | 0.8 / 0.8 | 0.8 / 0.8 | $0.000033 |
| express/pipeline/cold | 54.7 / 56.4 | 55.1 / 57.8 | $0.002240 |
| express/pipeline/warm | 54.7 / 54.8 | 37.5 / 60.5 | $0.002241 |
| express/matrix/cold | 27.5 / 59.2 | 28.4 / 28.7 | $0.001126 |
| express/matrix/warm | 27.2 / 27.6 | 26.2 / 27.4 | $0.001113 |
| express/monorepo/cold | 21.9 / 22.0 | 22.9 / 23.2 | $0.000897 |
| express/monorepo/warm | 0.8 / 0.8 | 0.8 / 1.0 | $0.000034 |
| flask/pipeline/cold | 32.5 / 33.2 | 33.9 / 34.2 | $0.001333 |
| flask/pipeline/warm | 32.1 / 32.3 | 33.0 / 33.6 | $0.001315 |
| flask/matrix/cold | 14.2 / 14.2 | 14.7 / 14.7 | $0.000582 |
| flask/matrix/warm | 14.2 / 14.7 | 14.3 / 14.7 | $0.000582 |
| flask/monorepo/cold | 12.7 / 12.9 | 14.0 / 14.2 | $0.000519 |
| flask/monorepo/warm | 0.8 / 0.8 | 0.8 / 0.8 | $0.000034 |
| cobra/pipeline/cold | 46.8 / 47.5 | 47.7 / 48.1 | $0.001918 |
| cobra/pipeline/warm | 46.5 / 46.6 | 2.9 / 20.6 | $0.001904 |
| cobra/matrix/cold | 36.2 / 36.3 | 36.9 / 37.2 | $0.001484 |
| cobra/matrix/warm | 36.1 / 36.6 | 22.8 / 36.0 | $0.001479 |
| cobra/monorepo/cold | 20.2 / 20.2 | 20.3 / 20.3 | $0.000826 |
| cobra/monorepo/warm | 0.8 / 0.8 | 0.8 / 0.8 | $0.000034 |

## Duplicate and overlapping execution

The Woodpecker driver pushed each commit to Forgejo, triggering a webhook pipeline, and then also created a manual pipeline. It measured only the manual pipeline and cleared its per-job cache directories when that pipeline ended, without waiting for the other one.

**This affected bench4 as well.** All 58 successful measured Woodpecker runs recorded odd pipeline numbers, from 1 to 131, and all 12 preflight runs recorded odd numbers, from 1 to 23. The bench4 Woodpecker database was removed during teardown, so its extra pipelines cannot be inspected individually. The numbering and the driver code used by bench4 indicate that every second pipeline was unmeasured. The same driver remained in the Woodpecker rerun, where saved records directly show six manual/push pairs, each overlapping. This came from the benchmark harness and should not be read as a general ranking of Woodpecker.

No similar duplicate or overlapping execution was found for the other systems:

- **Lorx:** pushes once and waits for the run matching that commit. Both bench4 and the rerun recorded consecutive measured runs 1–72, with no overlap between separate samples.
- **GitLab:** one push starts a pipeline. Measured runs were consecutive 1–72, with no overlap between separate samples.
- **Forgejo:** one push starts a run. Measured runs were consecutive 1–72. Forgejo did not record job timestamps, so its timing cannot be checked directly.
- **act:** runs one synchronous act push process per sample and waits for it. It records neither run numbers nor job timestamps.
- No sample across these systems had duplicate job verification records, a duplicate sample commit, or a verification record for a different commit. Parallel jobs within a matrix or monorepo run are intentional.

## Disk latency

Google Cloud Monitoring, one-minute samples of VM disk I/O latency on the 80 GB pd-standard disk. Times are 30 December 2026, WAT (UTC+1). The p95 here is across one-minute samples.

| Window | Start–end (WAT) | Mean latency (ms) | Median (ms) | p95 (ms) | Mean queue depth |
|---|---|---|---|---|---|
| bench4 Lorx | 07:49:07–08:43:47 | 10.4 | 4.2 | 36.5 | 0.77 |
| bench4 act (estimated) | 08:43:47–09:43:44 | 13.3 | 2.8 | 56.2 | 1.61 |
| bench4 Forgejo (estimated) | 09:51:05–11:09:14 | 22.8 | 8.5 | 63.3 | 2.79 |
| bench4 GitLab | 11:09:14–12:21:42 | 14.3 | 3.2 | 55.1 | 1.46 |
| bench4 Woodpecker | 12:22:08–13:29:53 | 75.2 | 18.8 | 362.0 | 11.82 |
| Lorx rerun | 13:42:08–14:33:19 | 76.0 | 21.5 | 518.6 | 8.11 |
| Woodpecker rerun | 14:46:00–15:43:00 | 763.9 | 812.3 | 1494.2 | 60.71 |

The act and Forgejo windows are estimates derived from their recorded run durations, starting after Lorx and ending before GitLab. About seven minutes between the two estimates are left unassigned to setup and teardown.

The Lorx rerun encountered slower disk conditions: mean latency was 76.0 ms, compared with 10.4 ms during original Lorx, and was similar to 75.2 ms during bench4 Woodpecker. The rerun also moved its cache onto this disk. Slower disk performance likely reduced some of the rerun gains and disadvantaged Lorx relative to act, Forgejo and GitLab, but its contribution cannot be separated from the storage change. The disk degraded further during the Woodpecker rerun. VM-level latency also depends on each workload; no direct throttling measurement was available.

## Failures and excluded Woodpecker results

Lorx in bench4, the Lorx rerun, act, Forgejo and GitLab each completed 72/72 measured runs without a failure. Preflight is separate from these counts.

Woodpecker in bench4 completed 58/72 measured runs. **14 failed**, all in ripgrep: 11 returned HTTP 401 and 3 returned HTTP 500. Woodpecker 3.21.0 used SQLite's default rollback journal, and its logs recorded database-is-locked errors, including during authentication lookups and pipeline creation. Failed samples did not retain their durations.

The database configuration was changed to WAL with a 30-second busy timeout and immediate transactions. The subsequent rerun covered only ripgrep and was stopped because it was not producing publishable data. Its 3 preflight runs passed. Cold pipeline completed 3/3 runs at 353.0, 541.4 and 458.3 seconds. Two warm pipeline runs failed: one build exited with code 101 after workspace files disappeared, and the next was missing the build verification line. A further warm sample was interrupted when the rerun was stopped. The flushed partial JSON contains only the three completed cold samples; the two warm failures are recorded in the log.

No database lock errors were observed in the Woodpecker rerun, but duplicate pipelines remained. Clearing cache directories after only the measured pipeline could have removed files used by the duplicate pipeline. This is a likely explanation for the missing files, not a confirmed one. The same cold pipeline cell had average disk latency of about 57 ms in bench4 and about 516 ms in the rerun. WAL is unlikely to explain most of the slowdown, although a contribution cannot be completely excluded. The duplicate-pipeline problem in the harness remains unresolved in this change.

The following Woodpecker values are diagnostic only. A dagger marks incomplete cells, whose values use only successful runs.

| Cell | Successful / 3 | Failures | p50 / p95 (s) | p50 cost |
|---|---|---|---|---|
| ripgrep/pipeline/cold | 3/3 | 0 | 294.9 / 324.3 | $0.012077 |
| ripgrep/pipeline/warm † | 1/3 | 2 | 260.0 / 260.0 | $0.010646 |
| ripgrep/matrix/cold † | 0/3 | 3 | — / — | — |
| ripgrep/matrix/warm † | 0/3 | 3 | — / — | — |
| ripgrep/monorepo/cold † | 0/3 | 3 | — / — | — |
| ripgrep/monorepo/warm † | 0/3 | 3 | — / — | — |
| express/pipeline/cold | 3/3 | 0 | 36.1 / 78.7 | $0.001478 |
| express/pipeline/warm | 3/3 | 0 | 29.8 / 31.3 | $0.001222 |
| express/matrix/cold | 3/3 | 0 | 55.9 / 81.0 | $0.002289 |
| express/matrix/warm | 3/3 | 0 | 42.1 / 42.5 | $0.001723 |
| express/monorepo/cold | 3/3 | 0 | 28.3 / 28.4 | $0.001160 |
| express/monorepo/warm | 3/3 | 0 | 18.3 / 19.1 | $0.000750 |
| flask/pipeline/cold | 3/3 | 0 | 23.4 / 23.6 | $0.000960 |
| flask/pipeline/warm | 3/3 | 0 | 22.4 / 23.1 | $0.000918 |
| flask/matrix/cold | 3/3 | 0 | 29.1 / 29.5 | $0.001193 |
| flask/matrix/warm | 3/3 | 0 | 27.9 / 28.0 | $0.001143 |
| flask/monorepo/cold | 3/3 | 0 | 15.9 / 16.2 | $0.000652 |
| flask/monorepo/warm | 3/3 | 0 | 14.8 / 14.9 | $0.000607 |
| cobra/pipeline/cold | 3/3 | 0 | 60.2 / 61.4 | $0.002465 |
| cobra/pipeline/warm | 3/3 | 0 | 17.3 / 22.0 | $0.000707 |
| cobra/matrix/cold | 3/3 | 0 | 70.3 / 72.4 | $0.002881 |
| cobra/matrix/warm | 3/3 | 0 | 17.1 / 17.2 | $0.000699 |
| cobra/monorepo/cold | 3/3 | 0 | 35.8 / 37.4 | $0.001467 |
| cobra/monorepo/warm | 3/3 | 0 | 7.7 / 7.7 | $0.000313 |

Stopped Woodpecker rerun, ripgrep/pipeline/cold (n=3, 0 failures): p50 / p95 458.3 / 541.4 s; p50 cost $0.018769. Warm pipeline had 2 recorded failures and no successful sample, so no percentile is reported.

## Other fairness caveats

- **Storage locations:** The Lorx rerun used /var/tmp on the root disk for its data and cache. The main working directories of act, Forgejo, GitLab and Woodpecker stayed in /tmp, a RAM-backed tmpfs, as did original Lorx. Outside those main directories, all systems shared job temporary storage under /var/tmp/lorx-bench-tmp, and Woodpecker used a separate host cache at /var/tmp/lorx-realistic-woodpecker-cache.
- **Matrix cells:** Each matrix cell consists of two parallel jobs on one toolchain. Matrix labels only separate temporary directories and caches. Every system used the same shared job script with Rust 1.85.0, Node v20.19.2, Python 3.13.5 or Go 1.24.4, even when labels named other versions. This is consistent across systems, but does not test multiple language versions.
- **GitLab cache_hit bug:** All 36 warm GitLab runs record cache_hit=false because the harness does not recognize GitLab's "Successfully extracted cache" message. This reporting error does not mean GitLab missed its cache. Lorx also records false because it links persistent cache directories without emitting a recognized restore message.
- **Disk and ordering:** The VM used an 80 GB pd-standard disk. Systems ran sequentially, and disk latency changed substantially during the day, as shown above.
- **Woodpecker:** Both bench4 and its stopped rerun had duplicate pipelines. bench4 also had SQLite lock failures. Woodpecker results are excluded from headline rankings.
- **Monorepo:** Warm monorepo runs can skip unaffected jobs through path filtering. Lorx's warm monorepo results should not be generalized to builds where every job executes.

## Total VM cost and evidence

The VM existed from 02:31:28 to 15:59:57 WAT on 30 December 2026, **13.47 hours**. At $0.147431/hour, estimated compute cost for its entire lifetime is **$1.99**, including earlier attempts, reruns and idle time. This is an estimate, not a billing statement, and excludes disk and network charges.

The results, logs, harness snapshots and analysis were copied and verified before the VM and its disk were deleted.
