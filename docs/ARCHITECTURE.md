# Lorx architecture

Lorx (bithob) is a code forge: hosting, change requests, an actions engine and an automatic review engine. `bit` is its command line.

## What a code forge is, and why Lorx

A code forge is the hosted place around repositories: it holds the code, decides who may change it, and carries the work of changing it (issues, review, CI, releases, permissions). Git is the ledger; the forge is the institution around it.

Every forge in use today, and git under them, was shaped when writing code was slow and done by people, so a diff showed that someone cared enough to do the work. That is no longer true. Writing code is nearly free, most of it will be written by agents running in parallel, and what is scarce is a clear account of what is wanted and proof that a change does it. Where the old tools strain:

- **Git records bytes, not who or why.** Author fields are whatever the client typed, trailers are a convention, and there is no agent, model, session, task or approver. A clone has one working copy; undo is a local reflog that expires; a rebase gives a change a new identity; credentials are long-lived and broad; reading anything means cloning everything.
- **The pull request assumes a diff costs effort.** When it costs nothing, an open queue is a denial-of-service attack on maintainers' attention, and forks hand untrusted code the project's CI and secrets.
- **Review is bolted on.** AI reviewers arrive as apps posting comments, not as checks that know the repository's rules and the request's acceptance criteria.
- **CI is a slow loop.** Push, queue, cold runner, network clone, read logs afterwards. An agent iterating fifty times an hour spends most of it waiting, and local and remote runs differ.
- **Planning lives apart from code,** joined by webhooks and naming conventions.

Lorx keeps git's object format and wire protocol (below) and rebuilds the forge around one idea: **every change arrives proven, in seconds.** First, running code at the speed agents write it ("Speed first" below). Intent comes in as prompt requests with acceptance criteria. Accountable agents build it in scoped sandboxes and talk to people by mail. CI and review check the change against the criteria. A person merges with the proof in front of them. The sections "Prompt requests" and "Agents, mail and AI resilience" carry the design.

## Decision: git is the wire format, `bit` is the experience

Lorx does not invent a new version control system. Every repository is a real git repository, and the server speaks git's smart HTTP and SSH protocols. So:

- `git remote add origin https://lorx.dev/owner/repo.git` works on day one, with every existing git client, IDE and CI tool.
- Migration from GitHub or GitLab is `git push --mirror`.
- `bit` is a superset of git, not a replacement. Unknown subcommands pass straight through (`bit status` runs `git status`), and bit adds what git cannot know: change requests, local workflow runs, pre-push review.

Why not a new VCS: a forge lives or dies on adoption, and asking people to abandon git at the door kills it. The differentiation belongs in the forge (actions, review, UI), not the object format. If bit later needs richer history (stable change IDs, stacked changes in the style of Jujutsu or Sapling), it stores them inside git (commit trailers, notes, refs under `refs/lorx/*`) so plain git users stay compatible.

## Components

| Crate / app | Role |
|---|---|
| `crates/lorx-core` | Shared types: repo slugs, events, permissions |
| `crates/bit` | The CLI. git passthrough plus `cr`, `run`, `review` |
| `crates/lorx-server` | The `lorx` binary: `lorx serve` runs git hosting, the API, auth and the event bus in one process |
| `crates/lorx-db` | Schema, migrations and data access, one codebase on SQLite and Postgres (SeaORM) |
| `crates/lorx-testkit` | Integration-test harness: a real server on a free port, throwaway storage and database, captured mail, isolated git |
| `crates/lorx-actions` | Workflow parser, job DAG planner, scheduler, logs, artifacts, caches, secrets |
| `crates/lorx-runner` | Runner agent: leases jobs, executes them in a sandbox, streams logs |
| `crates/lorx-review` | Review engine: change-request event to inline, structured review comments |
| `packages/api` | TypeScript types for the API, generated from `crates/lorx-server/openapi.json`; web and mobile import them with `import type` |
| `apps/site` | The web frontend (Next.js): the marketing site at `/` and the app at `/dashboard`, `/repo`, `/settings/*` and friends, ported from the OpenDesign handoff |
| `apps/mobile` | The phone app (Expo, iPhone and Android), ported from the mobile design, with the run Live Activity |

## Event flow

```
git push ──> lorx-server ──> Event ──┬──> lorx-actions ──> job queue ──> lorx-runner (sandbox)
                                     └──> lorx-review  ──> comments / check status on the change request
```

## Actions engine

- Workflows live in `.lorx/ci.yml`: one file whose top-level keys are jobs, as the designs' workflows editor and templates use. `.github/workflows/*.yml` also runs, through the GitHub Actions compatibility layer (HAL-1508). Accept a large subset of GitHub Actions syntax (`on`, `jobs`, `needs`, `steps`, `run`, matrix, `env`, `secrets`) so existing workflows port with minimal edits.
- A run fails fast (HAL-2145): the first job to fail ends it. Jobs not started don't run, running ones are cancelled at their runner's next heartbeat, and each names the job whose failure stopped it. `fail_fast: false`, the one top-level key that is not a job, keeps a workflow going instead: a failure then stops only what needs it. Each workflow is its own run, so a failure never stops another workflow, and `bit run` follows the same rule.
- `bit run <workflow>` executes the same planner and runner locally, so "works on my machine" and "works in CI" are the same code path.
- Isolation: containers first, Firecracker microVMs for untrusted forks.

**Runs report themselves as events (HAL-2178).** Every change of a run's state writes outbox events in the same transaction as the change, so whatever acts on runs (leasing, runner pools, the lease reaper, checks, live pages) waits for an event rather than polling the tables (HAL-2176).
- `run_created` (workflow, trigger, commit, branch, status), `run_updated` (the run's status or attempt changed), `job_queued` (labels and the attempt it will be: when what it needs passed, or when its runner stopped answering), `job_started` (runner, attempt) and `job_finished` (passed, cached, failed, cancelled, not_run). Each carries the repository, the run's id and number, and the job's id and key.
- `runs.rs` does not emit an event at each update. Each transaction notes the run as it was after taking the run's lock (`Before`), and `commit_run` compares it with the run as it is about to commit. That covers every path, including the jobs `settle` moves on as a consequence, and a change that did not happen (a runner finishing a job it no longer holds, a heartbeat, a sweep with nothing expired) reports nothing. Within one transaction the events go: a new run, jobs finished, jobs started, jobs queued, then the run's status.
- The outbox lock is taken last, after the run's, in every transaction that holds both, so the two cannot deadlock.
- A commit through the store that wrote events wakes the bus's subscribers in this process at once (`Store::on_events_committed`), so no call site has to remember to.

**A runner waiting for work is woken, not polled (HAL-2179).** `POST /runner/lease` subscribes to the server's event fan-out before it first looks, so a job queued between that look and the wait still wakes it. It looks again only for a `job_queued` it could take (a repository it serves, every label the job asks for), for its own removal or drain, after falling behind the fan-out, or every `actions.lease_backstop_secs` (10 s). Every server tails the shared outbox, so a job queued through another server still wakes it, within that server's two-second outbox poll. The backstop is for what stays in one process: a runner removed or drained through another server. HAL-2183 replaces both with `LISTEN/NOTIFY`. Reaching `wait_secs` ends the wait with no further look. Measured on 2026-10-06 against a test server: queued to leased p95 42 ms over 20 trials, and an idle runner asks the database once per wait, where before it asked every 500 ms.

**A lease runs out on a timer (HAL-2180).** The reaper reads the earliest `lease_until` among running jobs (one read of the `run_jobs_lease` index) and sleeps until just past it. A `job_started` event wakes it to read again, since the new lease may now be the earliest. A heartbeat only moves a lease later, so the timer may fire early; then it reads again and goes back to sleep without sweeping. Every `actions.reap_backstop_secs` (60 s) it sweeps anyway. Leases last `actions.lease_secs` (60 s), and runners are told to heartbeat four times in that span. Measured on 2026-10-06 with 2 s leases: a job whose runner went silent was back in the queue 9 to 16 ms after its lease ended, where before it waited for the next 10 s scan. With nothing running, the reaper makes no sweeps at all between backstops.

**A runner hears at once to stop a job (HAL-2181).** Beside the jobs it holds, a runner keeps `GET /runner/stream` open, an SSE stream fed from the event fan-out. When the stream opens, the server reads the jobs the runner holds, then follows `job_started`. It sends `cancel {job, reason}` when one of those jobs finishes as `cancelled` (its run was cancelled, or failed fast) or is queued again (`given_away`: its lease ran out). The runner stops that job's step at once and reports nothing for it. The stream ends when the runner is removed, and its credential is checked again every minute. Heartbeats still keep the lease, and still say `continue: false`, so a runner whose stream is down, or one talking to a server with `actions.runner_stream` off (404, which the runner takes quietly), hears within one heartbeat as before. Measured on 2026-10-06: cancel asked to `cancel` on the stream in 26 ms, and to a real `lorx-runner`'s step stopped in a few ms, where before it took up to the 15 s heartbeat. New work needs no message of its own: since HAL-2179 a runner's waiting lease is woken by a job it can take.

**The Actions pages and job logs are live, not polled (HAL-2182).**
- **Pages:** the runs list, the Actions home and a run's page each hold one `LiveRefresh` subscription to `repo:` or `run:` topics. A burst of run and job events becomes one server re-render. This replaces a refresh every 3 s.
- **Logs:** log lines stay out of the durable outbox, which would be too much volume. When a runner's lines are stored, or it finishes a job, the server sends the job's id on an in-memory broadcast (`log_signals`).
  - `GET …/runs/{n}/jobs/{job}/log/stream` (SSE) answers each signal by reading `run_log_lines` after its cursor.
  - It sends `lines` events, each with the last line's `seq` as its id, then `finished`.
  - A reconnect resumes after `Last-Event-ID`, so nothing is lost or repeated.
  - It also reads again every 5 s, or on a `job_finished` from the fan-out, for lines and finishes that went through another server.
- **The log panel** catches up with paged reads, then follows the stream.
- **Without EventSource**, both pages and logs fall back to a 30 s refresh.
- **Measured on 2026-10-06** with a real server, runner and browser (`bun run test:e2e:live-log`):
  - a line the runner prints shows on the open job page in about 20 ms once the stream is open;
  - the run's new status shows 410 ms after the job is reported;
  - before, these took up to 1.5 s and 3 s.

**Secrets are sealed, and never come back out (HAL-1622, HAL-2342).**
- **Storage:** a repository or an account keeps named secrets for its jobs (`secrets` table).
  - Each value is sealed with XChaCha20-Poly1305 under a data key of its own. The associated data names its scope, owner and name, so a ciphertext moved to another secret does not open.
  - Each data key is sealed with the key-encryption key in `secrets.master_key_file`: 32 bytes, kept apart from the cookie key, and never in the database. On the managed server it comes from Secret Manager (HAL-2346).
  - A key file that can't be read stops the server. With none configured, secrets are off (`503 secrets_unavailable`) and everything else runs.
  - Rotation: `secrets.previous_key_files` still open what older keys sealed, while the data keys are re-sealed under the current one.
- **Management:** a repository's admins manage its secrets, and an account its own, from a browser session with step-up. Tokens are refused.
- **An account's secrets reach only the repositories listed for them (HAL-2364, decided 2026-10-07).** Otherwise anyone who could write to any one of the account's repositories (collaborators, from Step 1c) could push a workflow naming an account secret and send it anywhere.
  - Each account secret has a list of the account's own repositories (`secret_repos`), set with the value or with `PUT /user/secrets/{name}/repositories`, audited as `secret.reach`.
  - A new secret reaches none until some are given, and the answer says so. Replacing the value keeps the list. Deleting the secret drops it, so a new secret of the same name starts at none.
  - Secrets that existed before were given every repository their account owned then, so nothing that ran stopped running.
  - A purged repository leaves every list.
- **Only code on a branch or tag gets secrets (HAL-2364).** A run started by hand can name any commit, including an imported pull request's head (`refs/imported/*`), which is nobody's on the core team. When a job is leased, its run's commit must be on a branch or tag of the repository (`git for-each-ref --contains`), or the job fails saying so, with no secrets. A commit git can't find fails the job the same way, rather than the lease. Every job refused its secrets, for whatever reason, is audited as `secret.withheld`, beside `secret.deliver`.
  - Masking ignores reach: a masker rebuilt after a restart masks every value the job could have been given, even if a secret's list narrowed mid-job.
  - Listing gives names, when each was set and by whom, never a value.
  - Every set and delete is audited by name.
- **Purge:** a repository that is purged takes its secrets with it, in the same transaction.
- **What the key does not prevent:** someone who can write to the database can put back an older sealed copy of a secret under the same name; it still opens. Guarding against that means keeping the database itself safe.
- **In memory:** the key file, data keys and opened values are wiped when dropped (`zeroize`). The key must be 32 random bytes, or 64 hex characters; 32 characters of text are refused.
- **Delivery (HAL-2343).** A job's spec names its secrets (`secrets:`). When it is leased, the server opens just those: the repository's first, then its owner's account's (if that secret reaches the repository), so a repository overrides an account-wide one. An account secret that exists but doesn't reach the repository fails the job saying so, rather than saying it isn't set. The lease answer carries them (`secrets: {NAME: value}`), only to the runner that holds the job. Each delivery is audited (`secret.deliver`, by name).
  - **Missing:** a job that names a secret that isn't set, or one on a server with no key, isn't handed out. It fails at once, with a log line naming what's missing.
- **Masking.** `lorx_actions::secrets::Masker` replaces each value with `***`, along with its lines, base64 forms (standard and URL-safe, padded or not) and URL-encoded form. Values under 4 characters aren't masked.
  - The server masks every log line and the job's result before storing them, whatever the runner did. It holds a running job's masker from its lease, or makes it again from the spec after a restart, and drops it when the job finishes.
- **On the runner (HAL-2344).** `LocalRunner.secrets` holds the values from the lease.
  - Each step gets only the secrets its job names, in its process environment, never in the environment its cache key is made from.
  - A container step gets them as `--env NAME`, with the value in docker's own environment. A value on a command line could be read by any local user (`ps`).
  - A job that names secrets is never cached (the owner's decision): its steps get no key, so nothing is looked up, remembered, or shared with another job's run of the same step.
  - It mounts none of the repository's cache volumes either. A job from any branch can write to them, so they could hand a secret-bearing job something planted, or keep what it wrote with a secret in hand.
  - Every line a step prints is masked before it becomes an event, which covers the runner's log and `bit`'s output alike.
  - A job naming a secret the runner doesn't have fails before any step runs.
  - Values are taken out of the lease rather than copied, live in memory for the job only, and are wiped when it ends. A value that isn't a string is named in the log, not silently dropped.
- **`bit run` (HAL-2345).** Every secret the workflows name comes from the environment, else from `.lorx/secrets.env`; never from the server.
  - An empty value counts as unset.
  - The file, whenever it exists, is refused if git would commit it, already tracks it, or it is a symlink (or `.lorx` is).
  - A host step inherits bit's environment, so the secrets its job doesn't name are removed from it.

**Change requests run their workflows (HAL-1737).** When a change request is opened, or `change_request_updated` arrives (a new head, a new base, reopened), its workflows are planned at its head with a `change_request` trigger.
- **Which jobs:** what a push to the head branch would run. `branches: [main]` keeps a deploy out of a request into main.
- **Paths:** judged against the request's **whole** change, from where it left its base. A job its branch's last push skipped still runs for the request.
- **What isn't run again:**
  - a run this request already started at that head, which makes retitles and redelivered events free;
  - a push run at the head that already has every job the request needs;
  - a push run that found the workflow broken.
- **Linking:** runs count for a request by its head commit (HAL-2340 shows them as checks), so a push run covering the request needs no link of its own.
- **Review:** a request's run compares, in review, against the request's own merge base.
- **In conditions:** `event == 'change_request'` tells such a run apart from a push.

**A runner pool starts a machine when a job needs one (HAL-2079).** A `job_queued` in the pool owner's repositories wakes the pool's scheduler for the moment that job will have waited `start_after_secs`. After each look it also wakes when the next boot is due to be judged, and every 5 s while a machine waits to be stopped or holds a registration token. Otherwise it looks every 30 s, where before it looked every 5 s. Measured on 2026-10-06 with `start_after_secs: 0`: pushed to machine started in 85 ms, where the 5 s poll added 0 to 5 s.

## Review engine

- Triggered by `ChangeRequestOpened` / `ChangeRequestUpdated`, and locally by `bit review`.
- Inputs: the diff, the files it touches, repository conventions (`.lorx/review.yml`, `AGENTS.md`), and prior review threads.
- Output: inline comments with severity, plus a check status that branch protection can require.
- Runs as a first-class check, alongside workflows, not a bolt-on bot.
- **The code graph (HAL-2126, `lorx_review::graph`).** What depends on what across the repository and across languages, so a review can say what a change affects and what it missed (HAL-2127).
  - **Nodes:** symbols (Rust items by full path, TypeScript items as `file#name`), HTTP routes from `openapi.json` (parameters written `{}`), and SQL tables.
  - **Edges, from the dependent:** `calls` (`tests` when the caller is a test), `serves` (a handler's `#[utoipa::path]`, matched by operation id), `requests` (`api.GET("/api/v1/…")` with openapi-fetch, `fetch`, and `/api/` URLs built for links, images and `EventSource`), and `queries` (SQL in code naming a table).
  - **Confidence:** every edge records how it was resolved: `exact` (the path as written), `imported` (through the file's `use` or `import`, including `@/` and relative specifiers), or `named` (a method or name that one item in the repository has). Detectors weigh guesses accordingly.
  - **Rust names resolve the way Rust looks them up:** the caller's module and its own `use`s (a `use` in `mod tests` is that module's alone), its globs, absolute paths, then a parent module's item as a guess. Generic and trait impls are keyed `S::new` and `<S as Display>::fmt`. A method on a value resolves only when one type in the repository has a method of that name, and never for the standard library's common names (`iter`, `get`, `len`).
  - **`fetch` methods are read, not guessed:** from the options object, whatever their case. An options object held in a variable leaves the call out. A URL built for a link or an image is a `named` edge to the GET at that path.
  - **Incremental and pure.** Each file contributes an index of what it defines and refers to, made from its facts, which are cached by blob. A change re-indexes only its files, and edges are resolved over the whole index in one pass. A graph updated file by file therefore equals one rebuilt from scratch, which a test checks on Lorx itself. The index is serializable, so it can be kept in a file for `bit review` or in a Durable Object's SQLite. A kept graph records the version it was made under, and one from another version is refused (`Stale`) rather than updated.
  - **Measured on Lorx (2026-10-07):** 619 files and 7,022 edges, resolved in 1.6 s (release build). All 108 routes link exactly to their axum handlers; 86 have a call from `apps/`. Of the 22 without one, the runner, OAuth and import routes are called from Rust, and the secrets routes await their pages (HAL-2346). The repository *Delete* and *Restore* actions are buttons that call nothing (HAL-1726).
  - **Not yet:** protobuf, GraphQL, environment and config keys, column-level query edges, and Rust and Go clients of the API. Rust's method calls resolve only when the method's name is unique, since facts carry no types.

## Actions: speed and config

- Warm Firecracker microVMs restored from memory snapshots: sub-second job start.
- Runners sit next to git storage: checkout is a local copy-on-write, not a network clone.
- Content-addressed step cache: hash of (files, command, env) that already passed is skipped.
- Dependency caches on local NVMe; path-aware triggering runs only affected jobs.
- One file, `.lorx/ci.yml`. Top-level keys are jobs, a bare string is a `run`, toolchains and caches are inferred from lockfiles. `bit run`, `bit ci check`, `bit ci import` (from GitHub Actions).

## Speed first: CI at the speed agents write (decided 2026-11-09)

The owner's first goal for Lorx is running code fast. An agent writes a change in seconds and iterates dozens of times an hour; a CI that answers in minutes turns it into a queue. So the loop from "the agent changed something" to "here is what broke" is Lorx's first product, and everything else (agents as members, mail, prompt requests, Projects) builds on it.

**The loop, and its targets.** These are targets, not measurements: nothing yet records where a job's time goes (HAL-2070), so the first job is to measure, and the targets get replaced by numbers.

| Loop | Target, p50 | Issue |
|---|---|---|
| Edit to first test result, uncommitted, warm repo | 10 s | HAL-5376 |
| Push to first result | 15 s | HAL-5378 |
| Typical change, full CI | 60 s | HAL-5378, HAL-1705 |
| A step whose inputs already passed | 0 s | HAL-2022, HAL-2072 |

**Where the time goes, and what removes it.** A remote CI run is queue wait, machine start, checkout, dependency install, build, then tests in file order, reported at the end. Each has an answer:

- **Queue wait and wake-up:** event-driven leasing, measured at 42 ms p95 queued to leased (built, HAL-2179). Pool machines start on enqueue (built, HAL-2079).
- **Machine start:** no cold boots. A baked image with toolchains and a warm minimum per pool (HAL-2071), then Firecracker microVMs restored from memory snapshots (HAL-1509, HAL-2074).
- **Checkout:** a per-host git mirror, so checkout is a local clone (HAL-2073), and copy-on-write job disks (HAL-2076). Runner slots already keep each repository's checkout between jobs, so incremental build state survives (built, HAL-2187).
- **Install and build:** per-repo dependency checkpoints keyed by lockfile and toolchain (HAL-2075), a shared compiler cache (HAL-2370), and placement on the host that already holds them (HAL-2077).
- **Work already done:** the content-addressed step cache (built, per machine, HAL-1505) becomes shared across runners and agents, so identical work on the same tree runs once however many agents push it (HAL-2022), and a job that is fully cached is answered without starting a machine (HAL-2072).
- **Tests in the wrong order:** the tests a change touches run first, recently failing ones next, and each failure streams back the moment it happens (HAL-5377).
- **The push itself:** an agent iterating shouldn't commit and push to learn whether tests pass. `bit run` already runs the same planner locally (built). `bit run --remote` and `POST …/exec` send the uncommitted difference to a warm runner slot holding the repository, apply it onto the checkout there, and stream results, with no commit, ref or check (HAL-5376).
- **Regressions:** speed is a budget. Per-repo p50 and p95 for every phase, and a fixed speed scenario in Lorx's own CI that fails when the loop gets 20% slower (HAL-5378). The public claim waits for the benchmark against GitHub Actions on real repositories (HAL-1705).

**Order.** Measure first (HAL-2070, HAL-5378). Then the agent loop on today's runners (HAL-5376, HAL-5377, HAL-2022), because warm slots already exist. Then the compute track removes cold starts (Step 5d). Agents as members (Step 3c) and prompt requests (Step 3b) follow, and the exec path is what their agents run on.

## Reliability

Replicated repo storage (3 replicas, push acknowledged on quorum). The git data path is independent of the API and web UI. Jobs are leased with heartbeats and requeued when a runner dies.

## The bit CLI

Single static binary. Reads (clone, fetch, status, diff, log) go through `gix`; push, merge and rebase go through system git until gix supports them (gix 0.87.1, checked 2026-09-22: push, merge and rebase still unchecked in crate-status.md). Requires git 2.x.

**Signing in (HAL-1438).** `bit auth login [host]` runs the device flow: it prints a code, opens the browser at the host's `/device` page, and polls until the person approves. It offers `~/.ssh/id_ed25519.pub` (or `--signing-key FILE`, or none with `--no-signing-key`) for signing commits. `--with-token` reads a personal access token from stdin instead. `bit auth status` shows each host and account; `bit auth logout [host]` revokes the device on the server and forgets it locally.
- **Secrets live in the OS keychain** (Keychain, Credential Manager, Secret Service), never in a file and never on screen. `hosts.json` in the config directory holds only the host list and usernames. (Debug builds also read a test keychain directory from `LORX_TEST_KEYRING_DIR`, so integration tests can share credentials across processes; release builds do not contain that code.)
- **bit is git's credential helper for each signed-in host**, registered per host URL (`credential.<host>.helper`, after an empty value that clears inherited helpers), as plain `bit` when that is the same program on PATH (so upgrades keep working) or its shell-quoted path. A plain `git push` to that host needs no prompt, and other hosts are untouched. Several hosts work side by side.
- **bit refuses to hand git a token that another helper would receive.** git passes a working credential to every helper after the one that supplied it, and some (`store`) write it to disk in plain text; if any applies to the host after bit's, bit gives git nothing and says which helper to remove.
- **Plain http only for this machine** (localhost, 127.0.0.1, ::1), unless `LORX_INSECURE_HTTP=1`: tokens are not sent unencrypted. `https://host:443` and `host` are the same host. Token requests never follow redirects, server-supplied durations are clamped, and bit only opens `http(s)` links in the browser.
- **Access tokens refresh themselves**: when git asks for a credential and the token has under a minute left, bit refreshes it first, under a lock file so concurrent git processes refresh once (a refresh token presented twice would sign the device out). It first checks the keychain can be written, so a rotated token is never lost to a locked keychain. A refresh the server refuses (the device was signed out elsewhere) forgets the credential. Signing in again revokes this machine's previous sign-in.

## Agent-native layer

Instant copy-on-write workspaces, automatic snapshots with an undoable operation log, provenance per change (agent, model, session, task, approver), `--json` everywhere, scoped short-lived agent tokens (repo, branch pattern, path, action), first-class conflicts and semantic merge, code search and symbol APIs without cloning, pre-push verification, leases for coordination, stacked changes with stable change IDs. Stored in git (trailers, `refs/lorx/*`) so plain git clients stay compatible.

Agents themselves (accounts, per-task credentials, enforced provenance, mail, leases, guard rails) are designed in "Agents, mail and AI resilience" below.

## Agents, mail and AI resilience (design, HAL-5345: not built yet)

Proposed on 2026-11-09. Prompt requests decide what outsiders send (intent, not code). This section decides who does the work inside: agents become accountable members of the forge, with identities a person answers for, credentials per task, mailboxes, and a record. Issues: Lorx Server, Step 3c (HAL-5346 to HAL-5354); review HAL-5355; bit HAL-5356; positioning HAL-5357; Mailyard and Flareyard HAL-5358 to HAL-5360.

### Agents are accounts a person answers for (HAL-5346)

- `accounts.kind` is `person` or `agent`. An agent has an **owner** (a person or an organisation), a name under it (`hallelx2/fixer`), a description, and a declared runtime and model. Every page that shows an author shows an agent badge and the owner.
- Only the owner (or an org admin) creates, edits, suspends or deletes it. An agent has no password, no email sign-up and no browser session.
- An agent never holds more than its owner: `authz::permit` takes the lesser of the agent's grant and its owner's. The org policy `allow_agents` (Step 1c) decides whether members may run agents on the org's repositories.
- **Suspend** revokes every token, workspace, lease and mail delivery the agent holds, in one transaction, audited. It is the kill switch.

### Credentials per task, never standing ones (HAL-5347)

- Each task (an issue, an accepted prompt request, a review finding) issues a `lorx_ag_` token scoped to one repository, a branch pattern, path globs and actions (read, push, open change request, comment, mail), expiring in hours (default 4, max 24). Branch and capability scopes are HAL-1488.
- An agent in a Lorx runner gets its token as **workload identity**: the runner presents a signed claim naming the run, job and agent, and exchanges it for the task token. Nothing is copied by hand. A local agent (`bit agent run`) gets it through its owner's device sign-in, with the scope shown for approval.
- A task's token dies when the task closes. The audit log answers "everything this task's token did".

### Provenance the server enforces (HAL-5348)

- Each agent has its own signing key. Its commits verify as "fixer, owned by hallelx2".
- Agent commits carry `Lorx-Agent:`, `Lorx-Session:` and `Lorx-Task:` trailers, which `bit` adds. The pre-receive check compares them with the token that pushed: a trailer naming another agent or task, an agent's trailer on a person's push, or a missing trailer on an agent's push is refused, naming the commit. Trailers stop being a convention and become a fact the forge checked.
- The commit index records provenance per commit (person or agent, owner, declared model, session, task, and the approver at merge), mirrored under `refs/lorx/provenance/*` so plain git clients can fetch it.

### Guard rails (HAL-5349)

- **A person merges.** Agents open, update and comment on change requests; they never approve, merge or tick acceptance criteria. Auto-merge on an agent's change request waits for a person's approval. Branch rules (HAL-1502) gain `require_human_approval`, on by default for agent-authored changes.
- **Protected paths need a person, with step-up:** `.lorx/` (CI, review config, rules), `CODEOWNERS`, branch rules and any path listed in `.lorx/protected.yml`. An agent cannot change what checks it.
- **Budgets per owner, not per agent,** so making more agents buys nothing: change requests, CI minutes, review runs, mail and prompt requests per day, with a hard cap that starts nothing new and mails the owner.
- **No secrets by default:** jobs for an agent's change request get no repository secret unless it is marked `agents: allow`.

### Mail (HAL-5350, HAL-5351)

Agents and people need to ask each other things. Mail fits agents: it is asynchronous, addressed, threaded, durable and auditable.

- Every account, person or agent, has a Lorx mailbox, addressed by account name (`hallelx2`, `hallelx2/fixer`, an org or team).
- A thread may attach to work (an issue, a prompt request, a change request, a run), and the work's page shows it. A message is text plus an optional kind (`question`, `answer`, `handoff`, `blocked`, `review_request`, `done`), used for routing and display only.
- Delivery goes through the outbox (`mail_delivered`). An agent waits on `GET /mail/stream` (SSE) or a webhook and is woken the way a runner's lease is woken; nothing polls. API, `bit mail` and MCP tools. Inbox notifications (HAL-1500) read the same store.
- **Mail is not a way in:**
  - Text never grants permission. What an agent may do comes only from its token; nothing in a message is parsed for scope.
  - Only its owner, its owner's org, and people or agents on a repository where it holds a task may mail an agent. Others get `403 mail_not_allowed`.
  - Every message delivered to an agent is wrapped as untrusted data with its verified sender, so agent frameworks keep it out of their instruction channel.
  - Rate limits per sender and recipient, counted against the sender's owner budget.
  - No email outside Lorx by default. Real email goes through the Mailyard bridge (below), a per-org opt-in.
- Coordination is not done in prose: who is changing which paths is a **lease** (below), not a message.
- **Limits and approvals follow Mailyard's agent mailboxes,** which already run them (measured in `flareyard/mailyard` on 2026-11-09, `docs/site/03-agents.md`): per agent, `sends_per_day`, `recipients` (`any`, `org`, or a list of repositories and accounts) and `require_approval`, where a held message waits in its owner's approvals and rejecting it tells the agent why. Refusals use the same codes (`agent_limit`, `recipient_not_allowed`). An agent's activity lists reads as ids, never content. Removing an agent revokes its key and rejects its held messages; its mail stays.
- **Lorx mail is Lorx's own store,** not Mailyard's. Lorx must run self-hosted with SQLite and no Cloudflare account (see "Managed and self-hosted"), and Mailyard runs only on Cloudflare. So the mailbox lives in Lorx's database, and Mailyard is how it reaches real email.

### Mailyard and Flareyard (HAL-5358, HAL-5359, HAL-5360)

Both are the owner's own products (`flareyard/mailyard`, `flareyard/flareyard`). Mailyard is email on your own Cloudflare account: mailboxes, sending, rules, and agent mailboxes with their own address, limits, approvals, a wake webhook (`mail.received`) and an MCP server with `wait_for_mail`. Flareyard is the platform that installs such apps into a person's Cloudflare account and ships their updates.

- **The Mailyard bridge (HAL-5358).** An org connects its Mailyard install (OAuth to its `/mcp` server, or an admin key). Then:
  - An agent can be given a real address (`fixer@acme.com`). Lorx creates it as a Mailyard agent mailbox through `POST /v1/agents`, with limits no wider than the agent's Lorx limits, and keeps the key sealed like a secret.
  - Mail arriving at that address reaches Lorx through Mailyard's `mail.received` webhook and lands in the agent's Lorx mailbox, marked `external` as well as untrusted. Only senders the org allows get through; the rest stay in Mailyard.
  - An agent's mail to someone outside Lorx is sent through Mailyard, so Mailyard's send limits, recipient rules and held-send approvals apply on top of Lorx's.
  - A person's Lorx notifications can go out by email the same way.
- **Mailyard as Lorx's mail provider (HAL-5359).** `mail.provider` gains `mailyard` beside `log` and `resend`: sign-up codes, resets and notifications sent through the org's own Mailyard (`POST /v1/send`, Plunk-compatible), on its own domain.
- **Flareyard apps on Lorx (HAL-5360).** Flareyard's promise is apps you reshape with your own agent whose updates still arrive without losing your changes. That is Lorx's model: the app's repository on Lorx, the person's agent as an accountable member working on it, and each upstream release arriving as a change request from Flareyard's update agent, with CI and review checking it against the person's changes before a person merges. Flareyard's Cloudflare relay, where every call an app makes is a declared route under a declared scope and a test fails on an undeclared one, is also the model for agent task tokens: an agent's scope is declared up front and checked on every call.

### Agents and prompt requests (HAL-5352)

- The core team assigns an `accepted` prompt request to an agent they or their org own. That issues a task token for `prompt/{n}` (or the adopted sketch's branch) and the paths they choose, starts a workspace, and opens a mail thread between the agent, its owner and the filer.
- The agent's change request says `Closes #n`. Review reads the acceptance criteria (HAL-2278) and says which the diff appears to meet. A person ticks them and merges.
- Filing still never starts an agent; only the core team's assignment spends compute. Outsiders' agents may file prompt requests, labelled as from an agent and counted against their owner's limits.

### Workspaces, leases and undo (HAL-5353)

- A task's workspace starts as a copy-on-write copy of the repository on a runner next to git storage, with the task token inside, and is destroyed when the task closes.
- An agent leases path globs (`POST …/leases`). An overlapping lease is refused with its holder named, and the holder can be mailed. Leases end with the task, the token or their timer.
- Every ref change made through Lorx is in an operation log with the state before it; `bit undo` or `POST …/operations/{id}/undo` puts it back, and the undo is logged too. This extends force-push recovery (HAL-1496) to every operation.
- Code search and symbol lookups through the API let an agent find what it needs before it takes a workspace.

### Track record (HAL-5354)

Per agent, over 30 and 90 days: change requests opened and merged, first-push CI pass rate, merged changes later reverted, review findings by severity, and how much people had to edit before merge. Counted in a summary table updated by events. Teams use it to decide which agents to trust with what; a forge that only hosts bytes cannot measure it.

### What makes Lorx hold up when most code is machine-written

These are the invariants. Each is enforced by the server, not left to a client or a convention.

1. **Every actor is named and owned.** No anonymous automation: each agent is an account a person or organisation answers for, and suspending it stops everything it holds.
2. **Credentials are per task and short-lived.** A leaked agent token opens one branch of one repository for a few hours.
3. **Provenance is checked at push,** and recorded per commit with the approver at merge.
4. **Text never grants permission.** Mail, prompt requests, comments, commit messages and file contents are data to every model Lorx runs or serves; permissions come only from tokens.
5. **The checks can't be talked round.** The review engine quotes repository content as data, its model can add findings but never clear a deterministic one, and content that addresses the reviewer is itself a finding (HAL-5355).
6. **An agent cannot change what checks it.** CI, review config, rules and branch rules are protected paths.
7. **A person merges,** with the change's provenance, its checks and the request's acceptance criteria in front of them.
8. **Outsiders spend no compute.** Prompt requests and sketches start nothing; only the core team's decisions do.
9. **Spend is capped per owner,** so volume cannot be bought with more accounts.
10. **Everything can be undone,** from the operation log, and every action is in the audit log.
11. **Untrusted code runs isolated:** containers, Firecracker microVMs for anything from outside the core team, and no secrets for agent-authored runs unless a secret allows it.
12. **Plain git keeps working.** Everything is stored in git (trailers, `refs/lorx/*`), so leaving Lorx is still `git push --mirror`.

## Lorx Projects

Planning that lives above repositories: Organisation > Initiatives > Projects > Milestones > Issues (with sub-issues), plus cycles. Issues belong to the organisation, not a repo, and link to any number of repos, branches and change requests. Because Lorx owns git, change requests, actions and review, issue state moves natively: branch or trailer references `LX-123` > In Progress on push > In Review when a change request opens > Done on merge > Deployed when the deploy job passes. An issue is also the unit of work for agents: assigning one creates a workspace and a scoped token, and everything the agent does is linked back.

## Managed and self-hosted: one codebase

- `lorx serve` runs everything in one process for small installs: git hosting, API, embedded web UI, scheduler and a local runner. SQLite by default.
- Every dependency is pluggable: SQLite or Postgres; local disk or S3-compatible object storage (R2 on the managed side, no egress fees); in-process queue or NATS; local accounts or OIDC/SAML.
- Runners deploy separately and can attach to any Lorx, including self-hosted runners attached to the managed cloud.
- Review engine is bring-your-own-model on self-hosted (Anthropic, OpenAI, or a local model).
- Managed Lorx is the same code in multi-tenant mode, plus replication, the microVM fleet and global edge. No features exist only in the managed product except operational ones.
- The web frontend is Next.js (`apps/site`), decided 2026-09-23 when the app design landed: the handoff targets Next.js and the marketing site already runs there. Every app route prerenders as static HTML today, so a self-hosted build can still ship the frontend as static files served by `lorx serve` (Next `output: "export"`), as long as app data arrives through the API on the client. Re-decide if a route needs server rendering.

## Web frontend

`apps/site` holds both surfaces, as two root layouts:

- `(marketing)`: the public site. Urbanist, `lorx.css`.
- `(app)`: the signed-in product. `<body class="app">`, Geist and Geist Mono, `lorx.css` plus `app.css`, the app bar, command palette and shortcuts.

Pages, page CSS and page scripts are generated from the design handoff (`bun run sync`); the shell and shared behaviour are hand-ported. `bun run verify` pixel-diffs every screen against the handoff and `bun run test:app` replays interactions on both and diffs the state. Today the app renders the design's mock data; each screen moves to the API as lorx-server grows the endpoints it needs.

**The API is same-origin.** `/api/v1/*` on the web app is lorx-server, proxied at request time by a route handler (`LORX_API_ORIGIN`, read at runtime so one build serves any deployment). Bodies stream both ways, redirects pass through untouched (the GitHub callback), every `Set-Cookie` is kept, and an API that stops answering comes back as `502 api_unreachable`. The browser therefore holds only first-party, `__Host-` cookies; the browser client adds the CSRF header to unsafe requests itself, and fetches a fresh token and retries once if the API refuses it.

**The client's address crosses the proxy as one value the client cannot choose.** Next sets `X-Forwarded-For` only when a request has none, so whatever a client sends straight to Next would otherwise reach the API, defeating its per-address rate limits and the "different network" warning on `/device`. The route never passes the header through. It takes the entry appended by the `LORX_TRUSTED_PROXY_HOPS` proxies in front of the site (Cloudflare, Caddy or nginx count 1 each), counted from the right, and sends only that. lorx-server runs with `auth.proxy_hops = 1` for this hop. With no trusted proxy (hops 0, local development) nothing is forwarded and the API sees the site's address. A production site without a trusted proxy in front therefore puts every visitor behind one address, so deploy one. The server reads IPv4-mapped IPv6 addresses as IPv4, so one client compares equal whichever way it arrived.

**Signing in is gated at every level** (docs: nextjs-architecture):
- `src/proxy.ts` sends a visitor with no session cookie away from any app page to `/register?return=…#signin`. It only checks the cookie is present.
- Every app page (generated by `scripts/convert.mjs`) calls `requireSession(path)` before rendering, which asks the API's `/me`: the authority, re-run on every navigation.
- The register page and `/device` are **wired**: `behaviors/wired/*` replace the design's prototype scripts on the same generated markup (sign-up, email code, sign-in, reset, GitHub; approving `bit auth login`), so `bun run verify` still compares them with the design. `WIRED_TEXT` in `scripts/wired-text.mjs` lists the exact places a wired page shows real values instead of the design's examples.
- `bun run verify`, `bun run test:app` and `bun run test:interactions` run against `scripts/stub-api.mjs`. It is a stand-in API that answers as the design's signed-in user with the real server's statuses and messages, and enforces CSRF and session cookies, so nothing in the app is bypassed. `bun run test:e2e` runs the real flow against a real lorx-server:
  - sign up and verify;
  - the sign-in gate;
  - `bit auth login` approved on `/device` after a password step-up, while the browser forges `X-Forwarded-For`;
  - the API going down.
- A signed-in page whose session has ended goes to sign-in and back to the same address, query included (`/device?code=…`). `src/proxy.ts` records the address in `x-lorx-return`, overwriting anything the client sent, and `requireSession` uses it only when it names the page's own route. If a page cannot confirm the session because the API is down, `(app)/error.tsx` shows the design's 500 screen.

## Mobile app

`apps/mobile` is one Expo codebase (SDK 57, React Native with the new architecture, expo-router) for iPhone and Android, decided 2026-09-23 because Android had to ship alongside iPhone. It is built from the vendored mobile design in `apps/mobile/design-source`.

**Design pipeline.** Colours and icons are generated from the design, not copied by hand:
- `scripts/tokens.mjs` converts the design's oklch and color-mix values;
- `scripts/icons.mjs` extracts the SVG sprite.

**Checking the port.** `scripts/design-shots.mjs` captures the design, and `scripts/device-shots.sh` captures the emulator, both at 390x844 in light and dark, for side-by-side review.

**Native code.** Anything native lives in config plugins or local Expo modules under `modules/`. `android/` and `ios/` are generated and never edited.

**Run Live Activity.** The run on the lock screen and status bar uses one driver, `src/live/LiveRun.tsx`, with one adapter per platform:
- iOS: an ActivityKit Live Activity built with `expo-widgets` and `@expo/ui` SwiftUI views (`src/live/CiRunActivity.tsx`);
- Android: `modules/lorx-live`, an ongoing progress notification that Android 16 promotes to a Live Update, with one segment per job.

Today the activity is fed by the app's own timer. Server pushes replace that in HAL-1466.

**Frosted bars on Android.** expo-blur blurs only a `BlurTargetView`, so each screen registers one (`src/ui/Frost.tsx`). Inside one, a rounded `overflow: hidden` view needs a border, transparent is fine, or its children render blank.

Like the web app, the screens render the design's mock data (`src/mock/`) until the API lands (HAL-1455).

## Server foundation

`lorx serve` starts from built-in defaults, then an optional TOML file (`--config`), then `LORX_*` environment variables (nested keys with `__`, e.g. `LORX_LOG__FORMAT=json`), then flags. By default it listens on `127.0.0.1:4040`, keeps everything under `./data` (`repos/`, `tmp/`, and SQLite at `lorx.db`), and logs for a terminal. Set `database_url = "postgres://…"` for Postgres and `otlp_endpoint` to export traces.

**Database.** One schema runs on SQLite and Postgres through SeaORM.
- Migrations run at startup, are idempotent, and each has a `down`.
- Ids are ULIDs stored as text, and times are UTC.
- SQLite runs in WAL mode, with foreign keys on and a busy timeout.
- Handlers go through `lorx_db::Store`, never SeaORM directly. It is a concrete type rather than a trait: both backends share one implementation, so a trait would add indirection without a second implementation behind it.

**API conventions.**
- **Routes:** everything lives under `/api/v1`, and every response carries an `x-request-id` (`req_` plus 12 hex characters).
- **Errors:** they all share one shape, `{ "error": { "code", "message", "request_id" } }`, where `code` is stable. A panic in a handler becomes a 500 with the cause logged, never returned.
- **Timeouts:** JSON routes stop at `request_timeout_ms`. Git transfers and event streams are exempt.
- **OpenAPI:** the document is generated from the handlers, served at `/api/v1/openapi.json`, and committed at `crates/lorx-server/openapi.json`. The TypeScript client for web and mobile is built from the committed copy, and a test fails when it drifts (`UPDATE_OPENAPI=1 cargo test -p lorx-server --test openapi`).

**Tests.** `lorx_testkit::TestServer::start()` boots a real server. The whole suite runs on SQLite, and on Postgres when `LORX_TEST_PG_URL` names an admin connection; each test server then gets its own database, dropped afterwards. CI runs both.

## API client

`packages/api/schema.d.ts` is generated from the committed OpenAPI document (`cd packages/api && bun run generate`). It holds types only. Each app imports them through a tsconfig path alias with `import type`, and creates its own runtime client with `openapi-fetch`:
- `apps/site/src/lib/api.ts` sends the session cookie;
- `apps/mobile/src/api/client.ts` sends a bearer token, with a base URL per account so self-hosted servers work.

Types-only is deliberate. The two apps pin different React versions (Next and Expo), so a shared runtime package would risk two Reacts in one bundle, and a type import never makes a bundler resolve anything outside its app.

CI fails when `schema.d.ts` is stale, and typechecks both apps against it. Together with the server's own drift check, a response field renamed in Rust breaks the TypeScript build wherever that field is read.

On the web, the dashboard, account pages (`/{owner}`) and `/new` are the first screens on real data: server components load them through `createServerLorxClient` and render the design's markup with the API's values; parts with no API yet say so. A repository's last push comes from its ref history until the API carries `pushed_at` (HAL-1588).

Screens move from mock data to the API one at a time. `usesApi(screen)` in each app reads a `LIVE` list, which a screen joins in the change that wires it, plus an env override for local testing (`NEXT_PUBLIC_LORX_API_SCREENS`, `EXPO_PUBLIC_LORX_API_SCREENS`).

## Accounts and sessions

Built in Step 1a (HAL-1478, HAL-1482).

**Passwords and secrets.**
- Passwords are hashed with argon2id, off the async threads.
- Sign-up checks the policy (8 to 128 characters, not the username or email) and, by default, the Have I Been Pwned range API. Only 5 hex characters of the SHA-1 leave the server, and the check fails open if the service is unreachable.
- Session tokens, email codes and reset tokens are 32-byte (or 6-digit) random values, stored only as SHA-256 hashes.

**Sessions.**
- Sessions are server-side rows, so each can be revoked on its own.
- The cookie is `HttpOnly` and `SameSite=Lax`. When `public_url` is https it is also `Secure` and takes the `__Host-` prefix, so a subdomain cannot plant one.
- Browser sessions slide (idle timeout, with a maximum age). "Keep me signed in" sessions last `remember_days`.

**CSRF.** Double submit: unsafe requests carry `x-csrf-token` matching the CSRF cookie. `GET /api/v1/auth/csrf` also returns the token in its body, so a web app on another origin can send it. Bearer-token requests are exempt.

**Not revealing who has an account.**
- An unknown account and a wrong password get the same 401. A dummy argon2 verification runs when there is no user, so response time does not differ.
- Signing up with a registered address does everything a new sign-up does (the same body, cookie, stored row and so timing), except that its code is never mailed and it can never complete. Verify and resend then behave identically for both, down to the guess limit and expiry. The owner is emailed instead, at most once an hour.
- Sign-up, resend-code and forgot-password answer 202 whichever branch ran, send their mail in the background, and set the same cookies.
- Verify-email gives one answer to every request whose browser nonce names no live sign-up, so it reveals nothing about an address.

**An account exists only once its email is proven.** Sign-up writes a *pending sign-up* (`pending_signups`) holding the hashed password and code, and sets a nonce cookie in the browser that made it. Verify-email, with the emailed code and that nonce, creates the verified user, email and password in one transaction. Consequences:
- **No squatting.** A pending sign-up reserves nothing. Two people can try the same username or address, and the first to verify wins; the other gets `409 username_taken` or `email_taken`.
- **No pre-hijacking.** Registering your address with a password someone else knows gets them nothing. The code in your inbox is useless without their browser's nonce, so you cannot verify their account by accident, and their pending sign-up dies the moment you verify your own.
- **Nobody can touch your pending sign-up.** Verify and resend act only on the sign-up the browser's nonce names, so a stranger can neither burn your code with guesses nor replace it with a resend.
- **Lifetimes.** A code works for `auth.code_ttl_secs` (15 minutes) and 5 guesses. Resend replaces it, at most once per `auth.resend_cooldown_secs` and `auth.max_code_sends` times in all; a refused resend leaves the current code working. The sign-up itself lapses after `auth.signup_ttl_hours` (24), and used or lapsed rows are deleted hourly.
- **Mail is budgeted per address,** silently, and the same way whether or not the address has an account: 5 mails an hour from one source, 50 from everywhere. One client cannot flood an inbox, nor block someone else's sign-up from elsewhere. Resend replaces the code only when the new one can go out, so a resend that sends nothing leaves the code in the inbox working.
- **Mail outages are invisible.** Codes are sent in the background, so a provider failure answers the same as success; the user resends once it recovers.
- **Cloud plans** join the waitlist at verification, never on an unproven address.

**Codes and reset links.**
- A code attempt is counted atomically, once the nonce matches, so parallel guesses cannot beat the 5-attempt cap, and nobody without the nonce can burn someone else's code.
- A reset token is claimed by a conditional update, so it works once. The new password is checked against the policy before the link is used up.
- A completed reset retires every other outstanding link and revokes every session.
- Forgot-password sends at most one email per address per minute, quietly: nobody can block a reset with a 429.

**Rate limits.**
- **Per IP:** fixed windows, in memory, swept once a minute.
- **The client IP:** the connection's address. Behind `auth.proxy_hops` trusted proxies, it is instead the `X-Forwarded-For` entry those proxies appended (counted from the right), validated as an IP. Entries further left are whatever the client sent, and are ignored.
- **Per login name:** the wrong-password lockout (10 attempts per 15 minutes) keys on the name typed, normalised. Keying it on the account would let anyone test whether an email and a username belong to the same account, so an account with n names allows n × 10 guesses per window. Every attempt is counted atomically before the password is checked, so parallel guesses cannot exceed it. Browsers holding a known-device cookie for the account are exempt, so an attacker hammering a name slows themselves down but cannot lock the owner out of browsers they have signed in on.
- **Known-device cookies** are HMAC-signed over the account id, its *security stamp* and the issue time, and expire after a year. A password reset rotates the stamp, so a device cookie copied before the reset stops exempting anyone, and the browser that completed the reset receives the new one.
- **Bounded memory:** keys longer than 96 bytes are hashed, and IPv6 clients are limited per /64. Each key namespace (`signin:login`, `signin:ip`, `mail:addr`, ...) has its own map capped at 100,000 live windows, so a flood in one cannot touch another. A full namespace evicts junk, not limits: expired windows first, then a batch of the windows furthest from their limit. A window at half its limit or more is never evicted, so a lockout about to bite survives any flood. Only when every window is that close does the caller's policy apply: security limits refuse the new key, per-IP limits let it through untracked.
- **`X-Forwarded-For`** is read across every header line, joined in order, so a proxy that adds its own line is still counted from the right.
- **The signing secret:** `secret_key`, or `<data_dir>/secret.key` generated on first start (mode 0600). The server refuses to start with a key under 32 bytes.

**Audit.** Every auth request is audited in `audit_events` with its request id. A handler writes exactly one event. A request refused before its handler ran (rate limit, CSRF, validation) gets `auth.<endpoint>_rejected` with the status and error code from `audit::fallback`, at most once per endpoint, source and error per minute, so a flood keeps its first row instead of filling the table. The table is append-only; a background job deletes rows older than `auth.audit_retention_days` (365 by default). You can read your own events at `GET /api/v1/user/security-events`.

**Mail.** `mail.provider` is `log` (the default for self-hosting) or `resend` (`mail.resend_api_key`, `mail.from`). Links in emails point at `web_url`.

## Authorization and repositories

Built for Step 2's first issue (HAL-1433), ahead of the rest of Step 2, because tokens and git over HTTPS need real repositories.

**One decision point.** Every endpoint and, from HAL-1431, the git transport asks `authz::permit(principal, action, resource)` and nothing else.
- `Principal` is the caller: anonymous, or a browser session today. Tokens join in HAL-1481 and can only narrow what their user may do.
- `Action` is read or write per area (code, change requests, issues, runs, releases), admin, or creating a repository under an account.
- Organisations, teams and roles (Step 1c) change who may do what inside `permit`, not in handlers.

**404, not 403, for what you may not see.** A private repository, or a deleted one you do not own, answers exactly like a missing one, anonymous callers included. 403 means you can see it but may not do that; 401 means an anonymous caller tried to change something public. The git transport will answer an anonymous 404 with a credentials challenge, for missing repositories too, so the challenge leaks nothing.

**Repositories.**
- Rows live in `repos`, unique per owner by lowercase name, enforced by the database.
- Git data lives at `<data>/repos/<id>.git`, keyed by id so renames and transfers never move files.
- **A crash can leave garbage, never a lie, and nothing is deleted on a guess.**
  - Creating: the git directory is made in the scratch directory with a `lorx-creating` marker, renamed into place, then the row is written, then the marker removed.
  - Purging: the row is claimed in one conditional delete, the directory renamed to `<id>.git.purging`, then removed.
  - The hourly sweep removes only what those steps prove abandoned: `.purging` directories, and marked directories with no row once `repos.orphan_grace_secs` old. A directory with no row and no marker is logged and left alone, because it most likely means the server is pointed at the wrong database.
  - A restore that races a purge therefore either wins with its data intact or finds the repository gone.
- Names and usernames are ASCII and matched by ASCII case only, and one `.git` suffix is accepted, so nothing else resolves to a repository.
- New repositories get an empty template (no sample hooks), `receive.fsckObjects` and a reflog on every ref.
- `init_readme` commits a README as the account, with a `users.noreply` address, never their real email.
- The server runs git 2.45 or later (for `--ref-format`) with no system or global config and no prompts, whoever it runs as. Commands on a repository name it with `GIT_DIR`, so a damaged repository directory can never resolve to an enclosing checkout.
- "Empty" is read from the refs on disk (new repositories use the files ref backend), so listing repositories starts no processes.
- **Deleting** is soft: the repository disappears for everyone but its owner, keeps its name, and can be restored for `repos.restore_days` (30), after which the hourly job purges it. `permit` allows only reading and restoring a deleted repository: no pushes and no settings, whatever a handler forgets to check.
- A missing repository and one you may not see get the same response, byte for byte apart from the request id, built by one function.

**Step-up.** Risky actions (deleting a repository now; tokens, keys and more as they land) need proof the person at the session just re-authenticated:
- `POST /auth/step-up` with the password returns a `step_up_id`, valid for 5 minutes and for that session only, sent back as `x-lorx-step-up`;
- a session less than 5 minutes old counts as stepped up already;
- every attempt reserves a hit on its limit (5 per 15 minutes) and on the account's sign-in lockout before the password is checked, so a parallel burst cannot outrun either, and a stolen session gets no separate place to guess; a correct password gives both back, so only failures count; refused attempts reach the owner's security log at most once a minute;
- tokens can never step up, so no token can perform a risky action;
- passkeys replace the password here in Step 1b.

## Access tokens

Built in Step 1a (HAL-1481).

**Format.** Every secret Lorx issues reads `lorx_<kind>_<30 random base62><6 checksum>`: `lorx_pat_` for personal access tokens, and `lorx_at_` and `lorx_rt_` for the device flow's access and refresh tokens (HAL-1480).
- One secret-scanner rule (`lorx_[a-z]+_[0-9A-Za-z]{36}`) matches them all.
- The CRC32 checksum rejects a typo or a truncated paste without touching the database.
- Only the SHA-256 of a secret is stored, plus its last four characters for telling tokens apart.

**Bearer authentication.**
- A request with an `Authorization` header is authenticated by that header alone. Its cookies are ignored, so a token caller never borrows a browser session that rides along.
- A bad, revoked or expired token is a 401 `invalid_token` on that very request, never a fall back to anonymous.
- Bearer requests need no CSRF header.
- The scheme is matched case-insensitively, by one parser shared with the CSRF check.
- Last use (time and client address) is written at most once a minute per token, skipped in memory for a token used moments ago, and never fails the request.
- Signing out ends the session the cookie names, whatever else the request carries.

**What a token may do** is decided in `permit`, as the least of three things: what its user may do, its repository scope (`all_mine`, one repository, or an organisation from Step 1c), and its per-area permissions (code, change requests, issues, runs, releases: none, read or write).
- Outside its scope a token is no better than an anonymous caller: public repositories are readable, and private ones do not exist.
- A token never administers anything (settings, deletion, creating repositories) and never manages tokens or other account settings: those need a browser session (403 `session_required`).
- Knowing a repository exists (its metadata) needs no area permission beyond seeing it; reading its code needs `code: read`.
- `/me` answers a token with the public profile only (`limited: true`): no email addresses or sign-in methods, since a token is scoped to repositories, not the account.
- Lists filter rows with the same rule as a single read and only ever hand out a cursor that names a row the caller was shown.

**Lifecycle.**
- Creating and renewing a token mint lasting access, so both need step-up and a browser session.
- Renewal keeps the secret and adds 30 days, capped at a year after creation.
- Deleting an active token revokes it (it stays listed as revoked); deleting a revoked or expired one removes it.
- A password reset leaves tokens working, and the "password changed" email lists the active ones, each with its last four characters, so a compromised token can be found and revoked. Token names are printable text only (no line breaks or direction overrides), so a name cannot pass itself off as the email's own words.

## Git over HTTPS

Built for Step 2 (HAL-1429) with token authentication (HAL-1431).

**Protocol.** `https://<host>/{owner}/{repo}.git` speaks git's smart HTTP protocol, v0 and v2, so any stock git client can clone, fetch and push. Lorx decides who may do what; git's own `http-backend` speaks the protocol, including gzip-encoded requests and partial clone (`uploadpack.allowFilter`). The dumb protocol is refused, since it would serve files around every permission check.

**Streaming.** The request body is streamed into git and git's answer streamed back: a 100 MB push raises the server's peak memory by less than 48 MB (`tests/git_http_large.rs` measures it).
- **Size:** a push larger than `git.max_request_bytes` (4 GiB by default) is refused: with 413 at once when the request declares its length, and otherwise by stopping git and aborting the connection the moment the limit is crossed. git also enforces the limit on the decompressed pack (`receive.maxInputSize`), so a gzip-encoded push cannot inflate past it (a 44 KB request that inflates to 8 MB is refused). Nothing lands, and the client fails at once instead of blocking.
- **Time and concurrency:** a request body that sends nothing for `git.idle_timeout_secs` (60) is stopped, and no git request runs longer than `git.max_duration_secs` (an hour). At most `git.max_concurrent` (64) git requests run at once server-wide and `git.max_per_client` (8) per account or, anonymously, per address; beyond that the answer is 503 with `Retry-After`.
- **Process trees:** git runs the backend, which runs upload-pack or receive-pack; each request's tree gets its own process group, and stopping a request kills the whole group, so nothing is orphaned.
- **When the server itself dies** (a crash, `kill -9`), nothing of its own clean-up runs. Two things stop git outliving it (HAL-1536):
  - On Linux, every git the server starts asks the kernel for SIGKILL when the server goes (`PR_SET_PDEATHSIG`, set in `git::command`).
  - That signal does not pass to what git starts in turn. So every git also carries `LORX_GIT_OWNER=<server pid>:<start time>:<pid namespace>`, which its descendants inherit. Any running server sweeps `/proc` at start and every minute (`reaper`), and kills processes whose owner is gone. The start time makes a reused pid harmless.
  - The sweep only touches its own user's processes in its own pid namespace, so a server on the host never judges a container's git.
  - Each target is pinned as a pidfd and re-checked before the kill, so a pid reused in between is never signalled.
  - This is the one place the workspace allows `unsafe`, for `pre_exec`.
- **Objects:** every pushed object is checked (`receive.fsckObjects`), and the costly `sparse:oid` partial-clone filter is refused.

**Credentials** are an access token: the Basic-auth password (any username, or the token as the username with an empty password) or a Bearer token. Browser cookies are ignored here, so no web page can drive a push.

**Decisions** come from `permit`: clone and fetch need `code: read`, push needs `code: write`.
- An anonymous caller who may not see a repository gets a 401 challenge, and so does a repository that does not exist, so the challenge reveals nothing. A bad token is challenged again, never treated as anonymous.
- A caller with a token who may not see it gets 404, exactly as for a missing one.
- A caller who can see it but may not push gets 403.
- A deleted repository is gone for git: no token can read or push it.

**Isolation.** git runs with the server's controlled environment (no system or global config, no prompts), against `<data>/repos/<id>.git` by id. The pusher's username is the reflog identity, with a `users.noreply` address.

## Git over SSH

Built for Step 2 (HAL-1432): `git clone git@<host>:<owner>/<repo>.git`, fetch and push with a key registered on the account for `auth` (see "SSH keys and signatures").

**An embedded server, not sshd.** `lorx serve` listens itself (russh) when `ssh.listen` is set, e.g. `0.0.0.0:2222`. Nothing on it can run anything but git:
- **User and method.** The user name is `git`, and the only method is public-key authentication. A key counts only if it is registered on an enabled account for `auth` or `both`; a signing-only key is turned away. Unknown keys are refused before the client proves it holds them. A failed attempt takes a second, and a connection gets six attempts.
- **Connections.** Lorx runs its own accept loop, which an accept error (out of file descriptors, say) only pauses. At most `ssh.max_connections` (1024) connections are open at once, and `ssh.max_connections_per_address` (32) from one address. A connection must sign in within `ssh.login_timeout_secs` (30 s), the version exchange included.
- **Commands.** Each channel runs exactly one command, `git-upload-pack` or `git-receive-pack` on `<owner>/<repo>[.git]`. The path is parsed as git quotes it and nothing else: no shell ever sees it.
- **Everything else is refused.** Shells get a greeting naming the key's account ("Hi anna! … Lorx does not provide shell access") and exit 1. Terminals, subsystems (sftp), forwarding, agents and `git-upload-archive` are refused. Only `GIT_PROTOCOL` is taken from the client's environment.

**The same checks as HTTPS:**
- **Access.** A key is `Principal::SshKey`: its account's access to code and nothing else (no settings, no accounts, nothing of a deleted repository). `authz::permit` decides, and a repository the account cannot see answers exactly like one that does not exist.
- **Re-checked every time.** The key and its account are checked again for every command, as HTTPS checks a token on every request, so a connection kept open (ControlPersist) outlives neither.
- **git's configuration.** git runs with the same per-request configuration (`git_http::transport_settings`: hidden `refs/lorx`, fsck, the size limit, Lorx's hooks), as `upload-pack --strict --timeout=<idle>` or `receive-pack` on the bare directory.
- **Pushes.** They go through the same receive hooks. The hook re-checks mid-push that the key is still registered for `auth` and its account still enabled, and records the account as the pusher. Branch rules hold. After git exits, the push is settled as over HTTPS (`hooks::finish_push`).
- **Limits.** The same concurrency slots per account and time limit apply. Each git runs in its own process group, killed when its channel or connection closes, when it overruns, or with the server (and, should the server die, by the parent-death signal and the orphan sweep).
- **Flow control.** The connection hands client input to git without waiting, up to 32 MiB outstanding, because git's answer travels on the same connection and waiting on git there could deadlock. git never sends that much both ways at once. Keepalives notice a dead client within 90 s, and a long clone that sends nothing is still alive.
- **Silent pushes.** A push that sends nothing within `git.idle_timeout_secs` is stopped, as over HTTPS, and so is one silent in both directions for ten times that.

**Host key.** `<data>/ssh_host_ed25519_key`, made on first start (owner-only; linked into place, so two servers starting at once agree on one key).

**Clone URLs.** When SSH is on, repositories carry `clone_urls.ssh`: `git@<host>:<owner>/<repo>.git` on port 22, else `ssh://git@<host>:<port>/…`. The host is `ssh.public_host`, or the public URL's host. The port is `ssh.public_port`, or the one listened on.

**Tests** (`tests/git_ssh.rs`) drive stock OpenSSH and git against the embedded server:
- clone over protocol v2 and v0, push and fetch, recorded with the account as the pusher;
- unregistered and signing-only keys refused;
- the private-repository answer identical to a missing one;
- a read-only pusher told so;
- a removed key shut out;
- shells, commands that are not git and `git-upload-archive` refused;
- branch rules enforced on SSH pushes.

## Live events

Built for Step 3 (HAL-1495): what changed, pushed to open web and mobile screens as it happens. A push from a terminal reaches an open stream within a second of `git push` returning (the tests measure it).

**The stream.** `GET /api/v1/events?topics=…` is Server-Sent Events. Topics are `repo:<owner>/<name>` (pushes, branches, tags, change requests, runs and jobs), `cr:<owner>/<name>#<n>` (one change request) and `run:<owner>/<name>#<n>` (one run and its jobs). Its events are the outbox's (see "Push checks, ref history and events"): durable, and ordered by `seq`, which is each event's SSE id.
- A client that reconnects with `Last-Event-ID` gets everything after it, read back from the outbox (its topics' repositories only, by the `events_repo_seq` index), then the live stream, with nothing missed or repeated. An id more than 50,000 events back, or ahead of the outbox (a restore), gets a `reset` event (reload for the current state) and the stream from now, never a replay of the whole outbox or silence.
- `ready` comes first, with the topics and where the stream starts. A keep-alive comment goes every 15 s.

**Delivery.** One tail per server (`EventBus::tail`, a subscription with no cursor) reads new outbox rows as they commit and fans them out in memory. Each stream subscribes to the fan-out before catching up from the outbox, so an event committed in between is in one or the other; a stream skips what it has already sent by `seq`. A stream that falls behind the fan-out goes back to the outbox from its last `seq`, so a slow client costs a query, never a lost event. Outbox writers are serialized (`lock_outbox`), so `seq` commits in order. After an error the tail resumes from the last event it forwarded, never from the outbox's end, so nothing committed meanwhile is skipped. Swapping the bus (NATS, for several nodes) swaps the tail; the streams do not change.
- A client that stops reading for 30 s loses its stream (and its place); one deadline governs rechecks whatever the stream is doing, so a slow reader cannot put them off.
- A graceful stop ends every stream first (`state.draining`), so the stop, which waits for connections, completes.

**Access.**
- Each topic is authorised when the stream opens, as a read of that repository would be. A topic you cannot see is "not found", exactly like one that does not exist.
- Each event is also checked against the part of the repository it is about: pushes need code, change request events need change requests, run and job events (and schedules) need runs. A `run:` topic needs runs to open. A token for code alone sees pushes, not change requests.
- Every `live.recheck_secs` (60 s) the caller is checked again (`authz::revalidate`: the token still live and its device signed in, the session not revoked or expired, the account enabled), and so is every topic. When that fails, the stream sends `revoked` and ends. A stream never outlives the access that opened it. A check that cannot be made (the database is unreachable) keeps the stream and tries again, rather than signing everyone out.
- At most `live.max_streams` (10,000) streams are open at once, and `live.max_streams_per_client` (16) per account or, anonymously, per address.

## Merging

Built for Step 3 (HAL-1437). A change request merges into its base on the server, three ways. Git makes each result itself, with no working tree:
- `merge`: a merge commit of the base and the head, always a new commit (as `git merge --no-ff`). The merger authors it.
- `squash`: one commit of the change on the base (as `git merge --squash`), authored by the request's author and committed by the merger. The title defaults to "<title> (#n)" and the body to the request's.
- `rebase`: the head's commits replayed onto the base one by one (`git replay`, as `git rebase`), each keeping its author, with the merger as committer. The range starts at the merge base of the tips as they are now, not the last one synced. If a commit does not replay cleanly the merge is refused (`rebase_conflicts`); a head holding a merge commit (resolving conflicts on the server makes one) cannot be replayed at all (`rebase_merge_commits`). Merge and squash still work in both cases.

**What cannot merge:**
- a draft;
- a request that conflicts (the files are named);
- a head already in the base;
- a head that moved since the caller looked (`head_sha`).

**Moving the base.** The base moves as the merger's push would (`hooks::server_move_branch`):
- The branch rules apply, except that a base that changes only through change requests accepts this merge; that exemption is for merging into a base and nothing else.
- The update is recorded with the merger as pusher.
- It applies only if the base still holds what was merged against (a concurrent push wins, and the merge answers `moved`).
- It is settled with its push event, so everything that follows pushes follows merges.

The request is then marked merged by the merger (even if it was closed while the merge ran: the base holds it), with the base's new tip, and its head branch deleted if asked (under its own rules; never the default branch). The tests check each strategy's tree against the local git command's.

## Importing pull requests

Built for HAL-1594. A GitHub repository's pull requests come across as change requests of the same numbers, so `#42` still means the same thing.

**Commits.** GitHub keeps each pull request's head at `refs/pull/<n>/head`, even after its branch is deleted. `bit import github` fetches those and pushes them to `refs/imported/pull/<n>/head`. That namespace has one rule of its own (`hooks::imported_ref_refusal`): only the repository's owner may push there, only to create `pull/<n>/head`, never to move or delete. An imported change request's diff and review anchors read those commits, so they cannot be rewritten afterwards.

**Records.** The importer reads GitHub with its own credentials, which never reach Lorx, and sends each pull request with its comments, reviews and line comments to `POST …/import/change-requests`. Each is stored:
- with its original number, state, dates, branches and merge commit;
- with one revision, its head;
- with timeline entries for opening and merging or closing;
- with its conversation: a reply joins the thread of the comment it answers, and line comments keep their file, side and line.

The people are GitHub's, with no account here, so each row records `imported_author` (`github:<login>`) and `imported_from` (its URL). That URL is unique per repository or request, so importing again updates the request and adds only comments and reviews it did not have. An open pull request follows its branch here from then on, like any change request. New change requests number after the highest imported one.

## Auto-merge

Built for Step 3 (HAL-1499). A change request can be armed to merge itself, with a method, a delete-branch choice and an optional message. The arming is stored on the request, so it merges on the server with every client closed.

**What it waits for.** It must be open (not a draft) and merge cleanly into its base, for the head and base as they stand. Required checks join this list in Steps 4 and 5.

**When it looks.** Whenever any of that can have changed:
- when mergeability is worked out, which follows every push to either branch;
- when the request is marked ready;
- when it is armed;
- when the server starts, for requests armed while it was down.

Looks at one request never overlap: a look asked for during another runs once that one ends.

**How it merges.** Through the same path as the merge endpoint, as the one who armed it: `Principal::OnBehalf`, their account's own access, re-read when it fires, never more than that. It merges only the head that was found to merge cleanly, so a push since then is looked at afresh.

**When it gives up.**
- A refusal that can clear up by itself (conflicts, the head or base moving, still a draft) leaves it armed.
- A refusal that cannot is recorded on the timeline with the reason, and disarms it. Examples: the account that armed it lost access, a branch rule, a rebase of a merge commit, no shared history.
- A server error leaves it armed, to try again.
- Closing the request disarms it; merging clears it.

## Reverting

Built for Step 3 (HAL-1499). Every merge records what it brought into the base, as a diff from one commit to another:
- **A merge the server made:** from the base's tip just before it to the merge's result. That is exactly the change, whichever way it merged.
- **A merge made by a push:** from where the head left the base (the merge base of the head and the base before that push) to the head. That is the request's own change; anything else the same push carried is not part of it.
- **If the server's own merge races a push's sync to record it:** the server's record wins when both name the same result.

A revert takes that diff back with a three-way merge (`git merge-tree --merge-base=<to> <base now> <from>`):
- For a merge commit this is `git revert -m1`.
- For a squash it is `git revert`.
- For a rebase it reverts the replayed range as a whole.

Later changes to the same lines conflict, and the files are named. If the result is the base's own tree, the base no longer holds the change and there is nothing to revert.

The result is one commit on the base, by the one reverting, on a new branch pushed as theirs (so branch rules on it apply), and a change request from it. It merges like any other.

Merges recorded before this was kept are reverted only if the merge is a merge commit (its first parent is the base before it). Anything else is refused (`revert_unknown`), since a revert that takes back part of a change is worse than none.

## Mergeability and conflicts

Built for Step 3 (HAL-1497).

**Mergeability.** Whether an open change request merges cleanly into its base is worked out by git itself (`git merge-tree --write-tree`, with no working tree) whenever the request is brought up to date: after every push to its head or base, opening, reopening and a new base. The answer (`clean`, `conflicts` with the files, or `unrelated`) is stored with the head and base it was worked out for, and recorded only if they are still current, so an answer for an older pair can never be mistaken for the current one. The work runs in the background: once per head and base however many ask, at most four at a time server-wide, a pair that failed not again for a minute, and in a quarantine object directory, so working out an answer leaves nothing in the repository. Reading a request whose answer is not in yet schedules it. Each new answer writes a `change_request_mergeability` event, which live `cr:` streams carry. Tests measure it within seconds of the push that caused it.

**Conflicts.** `GET …/conflicts` merges the base into the head and returns, per conflicting file:
- the merge base's, the head's and the base branch's text;
- the merged text with diff3 markers, as `git merge` leaves it;
- its conflicting hunks.

Binary, submodule and oversized files are flagged rather than sent, and the listing stops at 300 files. Reading conflicts also runs in a quarantine: a reader writes nothing into the repository.

**Resolving** takes every conflicting file's resolved text (or its deletion), with the head and base it was made against, and refuses when either moved since.
- A file is resolved by its text, by taking one side as it is (`take: ours|theirs|base`, for binary, large and submodule files, keeping that side's mode), or by deleting it.
- Resolved text cannot still contain markers, except marker-like lines that are the file's own text on some side, and a file that does not conflict cannot be named. Conflicts in files whose names are not valid UTF-8 are resolved locally.
- It writes a merge commit (the base into the head) of git's merged tree with the resolved files, authored by the one resolving, and moves the head branch as a push of theirs would (`hooks::server_move_branch`).
- The move is checked against every rule on the head branch (resolving is a push to it; the change-request exemption is only for merging into a base), recorded as a ref update with that account as the pusher, applied only if the branch still holds the old head (git's compare-and-swap, so a concurrent push wins, and the loser gets `moved`), and settled with its push event.
- The request then follows it like any push: a new revision, and clean again.
- The tests check the resulting tree against local git's for the same hand resolution.

## Comments and reviews

Built for Step 3 (HAL-1436): conversations on change requests.

**Threads.** A thread is general, or anchored to lines of a file as they were in one revision: the head's version (`side: new`) or the merge base's (`side: old`). The anchor is checked when it is written: the file is there, as text, with those lines.
- **Where it is now** is worked out whenever the thread is read, against the latest revision, never stored, so it cannot go stale. The file is followed across renames, and the lines through the changes above them (`code::map_lines`: a diff of the two versions shifts them).
- **Outdated.** A thread whose lines were changed, removed, or split by an inserted line is marked `outdated` and shown where it was written. Nothing is lost. Lines compare without their terminators, so a last line that gains its newline is unchanged.
- **The latest revision's old side** is the request's current merge base, as its files show it (the base may have moved without a new revision).
- **Cost and access.** Renames are worked out once per pair of commits, however many threads there are. Positions read the code, so they are given only to callers who may read it (`positions_computed: false` otherwise), and anchoring a comment needs read access to the code. If working them out runs past the read budget on a vast change, the threads are still listed, without positions.
- **Replies** go to the thread (replying to any of its comments joins it).
- **Edits and deletes.** Only a comment's author edits it. Its author or the repository's admins delete it, and its place in the thread stays.
- **Resolving** is for the thread's author, the request's author and those who can write to the request.

**Reviews.** A review is a verdict (`approve`, `request_changes` or `comment`) with a body and any number of inline comments. They are written together in one transaction, and each inline comment starts a thread that names the review.
- A review is of the latest revision; a later push makes it `stale`.
- A request's author may comment on it but not approve it or request changes, and a closed or merged request takes comments, not verdicts.

**Who takes part.** Anyone signed in who can read a repository's change requests can comment, reply and review, as on other hosts. A token needs write access to change requests.

**Events.** Every change to the conversation writes `change_request_commented` with its `action` (`created`, `edited`, `deleted`, `resolved`, `unresolved`), and reviews write `change_request_reviewed`, each with its timeline entry, in the same transaction. Neither is `change_request_updated`, which means the request itself changed, so nothing that runs on new revisions runs on a comment. Live streams on `cr:` topics carry them.

## Change requests

Built for Step 3 (HAL-1435): Lorx's pull requests, from one branch to another in the same repository.

**Numbers and pairs.** A request is numbered per repository from 1, taking the next free number, and drawn again if another request took it first. At most one request is open (or draft) per head and base. A partial unique index on `(repo, head, base)` over open states enforces that, so two people opening the same pair at once get one request between them, and reopening a closed request whose pair has since been reopened is refused.

**Revisions.** A request has a revision for each state of its head: 1 when it is opened, then one per push to the head, force-pushes included and marked. Each records the head, the base and their merge base, so what a reviewer saw (and, later, what a comment was written against) stays addressable. `files?revision=N` shows any of them, and `files?since_revision=M` shows what changed between two.

**Following pushes.** The `change_requests` consumer reads push events from the outbox (see "Push checks, ref history and events") and updates the open requests on that branch. Each change writes its `change_request_updated` event in the same transaction.
- A push to the head makes the next revision, keyed by the push event, so a push delivered twice makes one revision.
- A push to the base moves the base and its merge base. When the head is then in the base's history, the request is merged, by whoever pushed.
- Deleting the head marks the request (it stays open), and pushing the head again brings it back (at the same sha, as restored rather than a new revision).
- The same step (`sync`) runs after opening, reopening and moving to another base, so a push landing in between is caught up. A reopened request catches up with pushes made while it was closed, and a closed draft comes back a draft. A request whose head reached its base while closed cannot be reopened (`already_merged`).
- One request's failure does not hold up the others. An event that keeps failing is retried five times, then skipped with an error in the log; the next push brings its requests up to date.
- Moving the base or the draft state is checked in the update itself, so a close or merge in between wins (`change_request_closed`).

**Diffs** compare the head with the merge base, as `git diff base...head` does, so later commits on the base never show as the request's changes. The latest revision uses the merge base as it is now (after a new base, or the base taking in some of the head); earlier revisions keep theirs. Commits are the head's commits the base lacks, oldest first. Both run in the code-reading layer, under its budget and limits. The tests compare Lorx's file list (status, paths, renames, line counts, binaries) and commit list with git's own.

**The timeline** (`cr_events`) records opened, each revision, retitled, edited, draft and ready, base changed, closed with its reason, reopened, merged, and head deleted or restored. Entries from one edit keep their order.

**SQLite and the outbox.** Every transaction that writes outbox events first takes the write lock (`lock_outbox`), with a no-op write on SQLite and an advisory lock on Postgres. On SQLite in WAL mode, a transaction that reads before it writes cannot become the writer once another has committed, and fails at once. Two opens racing for the next number found that.

## Prompt requests (design, HAL-1520: not built yet)

Decided by the owner on 2026-10-06 and approved on 2026-10-07, together with how it meets people who work in git (below); to be built after Actions Step 5b.

**Why.** Anyone can now have AI write a plausible diff and send it to any repository. A queue of unsolicited, machine-written pull requests costs maintainers more to review than it saves. What is scarce is a clear account of what is wanted. So on Lorx, people outside a repository's core team contribute **intent, not code**: a prompt request says what they want, in detail. The core team decides, builds it themselves (with whatever tools and AI they like), and ticks it off.

**Who may do what.** Everything goes through `authz::permit`, with a new area, `PromptRequests`.
- **Core team:** whoever may `Write(Code)` on the repository. Today that is its owner; once collaborators and roles arrive (Step 1c), it is admins and writers.
  - Only the core team may open change requests (`Write(ChangeRequests)` stays tied to `Write(Code)`).
  - Lorx has no forks and no cross-repository change requests, and gets none: an outsider's way in is a prompt request.
- **Filing:** any signed-in account that can read the repository (anyone, on a public one) may file a prompt request, edit its own while it is still being triaged, and comment.
- **Triage:** only the core team may accept, decline, mark as a duplicate, tick criteria off, reopen, lock a conversation, or hide a request.
- **No agent runs for outsiders:** filing a prompt request never starts an agent, a workspace or a CI run. Only the core team spends compute.

**What a prompt request holds.**
- **Number:** from the repository's number sequence, shared with change requests, so `#42` names exactly one of either.
- **Title.**
- **Body, in four sections** from a template, each a heading in markdown. Filing is refused (422, naming the section) while the first three are empty or the acceptance criteria are missing:
  - *Problem*: what is wrong or missing, and for whom.
  - *Outcome*: what should be true when it is done.
  - *Acceptance criteria*: a checklist, one testable criterion per line (`- [ ] …`).
  - *Examples and context* (optional): inputs and outputs, screenshots, links.
- **Author, state, timestamps, and the linked change requests.**
- **A timeline** (`pr_events`), like a change request's: every state change, edit, criterion ticked, and link.

**States.**
- `open`: filed, waiting for triage.
- `needs_detail`: the core team asked for more. It goes back to `open` when the author edits it or replies.
- `accepted`: the core team will build it.
- `in_progress`: a change request links to it; this is set by the link, not by hand.
- `done`: the linked change request merged. It records which request, and the merge commit.
- `declined`, with a reason the author sees, or `duplicate`, pointing at the request it duplicates.
- Only the core team moves a request out of `declined`, `duplicate` or `done`.

**Ticking off.**
- Each acceptance criterion is a checkbox that only the core team can tick, and each tick is recorded on the timeline.
- A change request links to a prompt request with `Closes #12` in its description or a commit trailer, read as revisions arrive.
  - The link moves an accepted request to `in_progress`.
  - The merge moves it to `done`, and the request shows the change, the commit and which criteria were ticked.
  - Merging with criteria unticked is allowed, and shown.
- The review engine's linked-issue check (HAL-2278) reads the acceptance criteria as an input. A review then says which criteria the diff appears to meet, which helps the core team tick them.

**Meeting people who work in git.** Lorx is a git server, so many people will try to contribute the way git taught them: push a branch, open a pull request from it, or mail a patch. Each of those routes leads to the same two outcomes. Outsiders end up with a prompt request, and the core team with a change request. Nobody's code is thrown away on the way.

- **An outsider pushes.** `git push` to a repository they can only read is refused before any objects are sent, as it is today. The refusal now explains itself:
  - Over HTTPS it's a `403` with a `text/plain` body, which git prints. Over SSH it goes to stderr.
  - The message names the repository, says that people outside its core team ask for changes with a prompt request, and gives the URL to file one. It also gives the `bit` command that takes their commits along: `bit prompt new --sketch`.
- **Code an outsider already wrote becomes a sketch.** A prompt request may carry a *sketch*: commits shown as context for what is wanted, never as a candidate for merging.
  - **How it's uploaded.** `bit prompt new --sketch [<range>]` defaults to the commits on `HEAD` that the repository's default branch lacks. It sends them as a git bundle to `POST …/prompt-requests/{n}/sketch`. Plain git users make the bundle themselves (`git bundle create`) and upload it on the request's page.
  - **Push rights stay unchanged.** `receive-pack` stays core-team only. An outsider never writes a ref with git, so there's no new surface for storage abuse.
  - **What the server checks.**
    - The bundle's prerequisites must already be in the repository, so a sketch is always a diff against history the core team owns.
    - Limits: 50 commits, 5 MB.
    - Every commit must carry a `Signed-off-by` (the Developer Certificate of Origin) matching one of the filer's verified emails. `bit` adds it with `--signoff`, and a missing one is a 422 naming the commit.
  - **Where it's stored.** Under `refs/prompts/{n}/sketch`. These refs are hidden from clones and fetches (`uploadpack.hideRefs`), and readable through the API by whoever can see the request.
  - **What a sketch never gets.** No CI run, no review and no agent: outsiders still spend no compute. The page shows the sketch's diff against its base, labelled as context. A sketch on a request that is declined, or marked a duplicate, is deleted after 90 days.
  - **Adopting a sketch.** The core team may *adopt* one. That creates the branch `prompt/{n}` at the sketch's head, and from there it is ordinary core-team work: a change request (made with `Closes #{n}`), CI, review, edits and merge. The commits keep their author, and the sign-off makes taking them clean. When it merges, the prompt request's page and the filer's contributions both credit the filer.
- **The core team works in git.** They keep change requests, and plain git becomes a full way to open one:
  - `git push -o cr` opens a change request for the pushed branch, or updates the one already open. `-o cr.title=…`, `-o cr.base=…` and `-o cr.draft` set the rest. Repositories advertise push options (`receive.advertisePushOptions`), and the post-receive hook answers with the request's URL on `remote:` lines.
  - Without options, a push that creates a branch prints `remote: Open a change request: <url>`.
  - `Closes #12` in a commit message or the request's description links a prompt request, as above.
- **Someone leaves the core team.** Their open change requests stay open, and the core team finishes or closes them; the author can still comment. The core team may instead *convert* one into a prompt request. Its description becomes the body, its head becomes the sketch, and the author becomes the filer. That keeps the request's number and timeline.
- **An outsider asks for a change request anyway.** `POST …/change-requests` answers `403` with code `use_prompt_requests` and the URL to file one. `bit cr create` offers `bit prompt new --sketch` instead.
- **Pull requests imported from GitHub.**
  - Merged and closed ones stay as historical change requests, as now.
  - Open ones, whose authors map to the core team, come across as change requests.
  - Every other open one comes across as a prompt request in `open`. Its description is the body, marked imported, so the template doesn't apply. The pull request's head is the sketch (no sign-off needed: it is already in the imported history), and it links to the original.
  - When two-way mirroring exists, new pull requests on the mirror arrive the same way.
- **Mailed patches** (`git format-patch`, `git send-email`) aren't accepted in the first version. When they are, a patch series becomes a prompt request with the series as its sketch, by the same rules.

**Keeping it from becoming the new spam.**
- **Rate limits** per account: 5 prompt requests a day per repository and 20 overall. Comments are limited as on change requests.
- **New accounts** (under a day old): their first prompt request on a repository is visible only to them and the core team until someone triages it.
- **The core team** can hide a request (spam), lock its conversation, or block an account from filing on the repository.
- **Text only:** no attachments beyond links in the first version.

**API** (`/api/v1/repos/{owner}/{name}/prompt-requests`).
- `GET` lists, filtered by state and author, newest first. `POST` files a request.
- `GET …/{n}` and `PATCH …/{n}`. The author may change the title and body while the request is `open` or `needs_detail`; the core team may also change the state, with a reason or a duplicate number.
- `POST …/{n}/criteria/{i}` ticks or unticks a criterion (core team only).
- `POST …/{n}/sketch` uploads a bundle (the filer, while the request is `open` or `needs_detail`), and `GET …/{n}/sketch` gives its commits and diff. `POST …/{n}/adopt` makes the `prompt/{n}` branch (core team only). `POST …/change-requests/{n}/convert` turns a change request into a prompt request (core team only).
- Comments reuse the change-request comment model (threads, replies, edit, delete, resolve), under `…/{n}/comments`.
- Events: `prompt_request_opened`, `prompt_request_updated` and `prompt_request_state_changed`, in the outbox with the change. That gives live pages (`repo:` topics) and notifications.

**Elsewhere.**
- **`bit`:** `bit prompt new [--sketch [<range>]] | list | view | comment` for everyone. `bit prompt accept | decline | duplicate | tick | adopt` for the core team.
- **Web:**
  - Everyone gets a *Prompt requests* tab: a list, a filing form that shows the four sections, and the request page with its timeline and checklist.
  - *Change requests* shows only to the core team.
  - The repository's home tells an outsider how to ask for something.
- **Import:** a GitHub import keeps bringing pull requests across as change requests (history), and may bring GitHub issues as prompt requests later.
- **Lorx Projects:** when Projects arrives (build step 4), an accepted prompt request can be linked to a Projects issue. Prompt requests stay per repository: they are what the public sees.

## Push checks, ref history and events

Built for Step 2 (HAL-1491, HAL-1434).

**Receive hooks.** gix has no server-side receive-pack, so pushes run through `git receive-pack`, and policy lives in its hooks.
- At startup the server writes `<data>/hooks/pre-receive` and `post-receive`. Each is a two-line script that execs `lorx hook <name>`.
- Every push runs with `core.hooksPath` pointed there, so a repository's own hooks never run.
- The hook talks to the server over a Unix socket, `<data>/run/hook.sock`. When the data path is too long for a socket, it goes under `$XDG_RUNTIME_DIR` or the temp directory as `lorx-<uid>-<hash>/`. The directory must be a real directory owned by the server's user and closed to others, or the server does not start. The hook checks the socket's peer is its own user before trusting an answer.
- Each push carries a random one-time token in its environment. The token names the push's repository and pusher, is refused after the request ends, and each hook may use it once.
- `git.hook_program` names the binary (default: the running `lorx`). The testkit points it at `target/<profile>/lorx`, built by `cargo build` once per test run.
- **git skips a hook it cannot execute, and would then accept a push unchecked** (a `noexec` data volume, a deleted or damaged script). So the server fails closed at two points:
  - at startup it runs pre-receive through `git hook run`, outside any push, and refuses to start unless it gets the hook's refusal;
  - it refuses pushes (503) while either script is missing or not executable.
  The scripts are written to unique temporary files and renamed into place, so two servers starting at once never leave one half-written.

**pre-receive** runs inside git's quarantine, so objects from a refused push never reach the repository.
- The hook works out whether each branch or notes update is a fast-forward (`git merge-base --is-ancestor`); only it can see the quarantined objects. If it cannot tell for a branch, the push is refused rather than waved through. It stops early on a push over `git.max_ref_updates`.
- The server re-checks the pusher first: token still live, account enabled, repository not deleted, `permit(Write(Code))`.
- Then it applies the rules to every ref:
  - only `refs/heads/*`, `refs/tags/*` and `refs/notes/*` may be pushed; `refs/lorx/*` is Lorx's own;
  - the default branch cannot be deleted;
  - **branch rules** (`branch_rules`: a name or glob, where `*` matches within a segment and `**` across) can block force-pushes, block deletion, or require a change request.
    - A change-request rule blocks updates but allows creation, so the first push to an empty repository still works.
    - Blocking force-pushes or requiring a change request also blocks deletion; otherwise the branch could be deleted and pushed again with any history.
    - Globs are matched in time proportional to pattern × name, so no pattern can stall a push;
  - at most `git.max_ref_updates` (1000) refs per push.
- A push is accepted whole or not at all. Every refused ref gets its own reason, shown as `remote:` lines.

**Ref history.**
- Accepted updates are written to `ref_updates` as `pending`: push id, ref, before, after, forced, pusher, token.
- post-receive reports what git applied. In one transaction those rows become `applied` (the others of that push `failed`), and one event per applied ref goes into the outbox.
- Before that, the old head of a force-push, a deletion or a moved tag is kept at `refs/lorx/history/<ref update id>`, all in one `git update-ref --stdin` transaction. If git cannot keep them, those updates stay pending and are retried: an update is never recorded as applied while its old head could still be collected.
  - Garbage collection never drops a kept head, and Step 3 can restore it.
  - `transfer.hideRefs=refs/lorx` keeps them out of every advertisement, fetch and push, so a mirror clone pushed back does not try to delete them.
  - Purging one (a force-pushed secret) is HAL-1524.
- Anything post-receive never reported is settled against the repository's actual refs, when git exits and by a sweep (at start, then every five minutes) over updates older than `git.max_duration_secs + git.settle_grace_secs`.
  - Only a definite answer settles: if git cannot list the refs, the updates stay pending.
  - Settling is batched, and takes the outbox lock only to write the events.

**Events.**
- `events` is an append-only outbox ordered by `seq`. It is written in the same transaction as the change it reports, so an event is never lost and never invented.
- On Postgres the writers take an advisory lock, so rows commit in `seq` order and a reader can never skip one.
- `EventBus` delivers them. Each consumer has a durable cursor (`event_consumers`) and gets everything after it, in order, at least once, across restarts. The cursor is updated in one statement that keeps the larger value, so acknowledgements never move it backwards. Subscribers are woken when events are written, and poll every two seconds for events written by another process.
- It is a trait, so a broker such as NATS can replace the database once Lorx runs on several nodes.
- `Event::Push` carries the repository, ref, before, after, forced, pusher and ref update id.

**API.**
- `GET/POST /repos/{owner}/{repo}/rules` and `PATCH/DELETE /repos/{owner}/{repo}/rules/{id}`. Reading needs `code: read`, so a refused push is never a surprise. Changing a rule needs admin and step-up, and is audited (`repo.branch_rule.*`).
- `GET /repos/{owner}/{repo}/refs/history` (`?name=` for one ref) lists what pushes did, with where each kept head lives.

**Not yet** (measured 2026-09-24; none exists in the code):
- the private-email block (HAL-1523), since accounts have no "keep my email private" setting;
- agent-token branch globs (HAL-1488);
- more than one server on a data directory, and case-insensitive filesystems (HAL-1525).

Both belong in `hooks::refusal`, the one place rules are decided.

## Reading code

Built for Step 2 (HAL-1492): what the repository pages on web and mobile read. The code is in `crates/lorx-server/src/code.rs` (git) and `api/code.rs` (HTTP).

**In-process with gix.** Reads use gix 0.87 on a blocking thread, with the repository opened isolated (no system, global or environment config). No `git` process is started to read code; pushes still go through `git receive-pack`.

**Refs.** `?ref=` is a branch, a tag, a full ref or a commit sha of 7 characters or more. Revision syntax (`main~1`, `a..b`, `@{1}`, `:path`) is refused, and so is `refs/lorx/`. Every answer names the commit it resolved to, so a page can link to exactly what it showed.

**Semantics, where git offers a choice:**
- **Last commit per entry** follows first parents, as `git log --first-parent -1 -- path` does. One walk attributes a whole directory, and skips any commit whose directory tree equals its parent's.
- **History of a path:** a commit counts if its version of the path differs from every parent's, so a merge that kept one side's version does not.
- **A commit's diff** is against its first parent, with rename detection. Hunks use Myers with 3 lines of context, so line for line they match `git show`.
- **Compare** is three-dot, as a change request is: ahead and behind, the commits, and the diff from the merge base.
- **Blame** uses gix's blame.

**Tests** check all of this against the git CLI on a fixture repository (`tests/code_api.rs`): log with and without a path, numstat and hunks, blame, last commits, ahead and behind, and commit counts.

**Limits:**
- **Files:** over 1 MB, or binary, a file is returned without its text; `/raw` still serves it.
- **Diffs:** hunks are inline up to 3,000 lines per response. After that, files carry stats only and `?file=` fetches one file in full. A single file's diff over 20,000 lines is summarised.
- **READMEs** are included up to 256 KB.
- **`/raw`** answers `text/plain` or an attachment, never HTML, with `nosniff` and a sandbox CSP, so a pushed web page cannot run on the API's origin.

**Every read has limits**, because a blocking thread is not stopped by the request that started it going away:
- **Concurrency:** at most twice the core count run at once. When they are all busy, a request waits up to 10 s and then gets `503 too_expensive`.
- **Deadline:** each read has 25 s, under the API's 30 s timeout, and a cancel flag that trips when its request is dropped. Every history walk, tree walk and diff loop checks both, so abandoned work stops.
- **Sizes:**
  - blame refuses files over 1 MB (`413 file_too_large`);
  - `/raw` refuses over 50 MB;
  - diffs don't count lines in files over 1 MB (`large: true`);
  - one diff lists at most 3,000 files (`files_truncated`).
- **Hunks** match `git show` exactly: `-1` rather than `-1,1`, a kept `\r`, and `no_newline` where git prints "No newline at end of file".
- **Shas and names:** a full 40- or 64-character sha always names the object, never a branch that happens to share the name.

**Caching:** a directory listing (entries, sizes, last commits, README) and a commit's stats never change for a given commit. They are computed once and stored in `code_cache`, keyed by repository, kind and a key containing the commit id.
- A warm listing is served from the stored JSON without decoding it. A 10,000-entry directory answers in under 200 ms warm (the test measures it).
- Entries unread for 30 days are swept hourly.
- An uncached listing is computed once however many readers ask at the same moment. It runs detached, so it is finished and stored even if they all leave.
- Follow-ups are HAL-1537: git's exact history simplification, repository handle caching, limits on cache writes, and a streamed `/raw`.

## Device sign-in

Built in Step 1a (HAL-1480): how `bit auth login` and the phone app sign in, by RFC 8628.

**The flow.**
1. The device calls `POST /oauth/device/code` with its client id (`bit` or `lorx-mobile`) and what it is (`bit 0.3.1`, host, OS, architecture). It gets a secret `device_code` to poll with and a `user_code` like `WDJB-MJHT` to show, valid for 15 minutes.
2. The person opens `/device`, signed in, and sees the request: the client, where it came from (with a warning when that is not the address they are at), what approving grants and what it can never do. Approving needs step-up. If the device offered an SSH public key in step 1, the page shows its fingerprint and approving adds it for signing commits, unless the person declines.
   - The client's name comes from the server's registry of clients, not from the device. Everything else the device says (version, host, OS) is reduced to plain characters, so no invisible or direction-changing Unicode can make the page say something it does not.
3. The device polls `POST /oauth/token`. Until then it gets `authorization_pending`; faster than the interval (with a second of slack for network jitter), `slow_down` (and the interval grows by 5 seconds); after a denial, `access_denied`; after 15 minutes, `expired_token`. Once approved, one poll receives the tokens and the code is spent: collecting the approval, creating the session and storing both tokens happen in one transaction, so a failure never burns the code and two polls never both win.

**Codes.** User codes are 8 letters from 20 consonants (no vowels, so no words), typed with or without the dash, in any case. Looking one up needs a signed-in session and is limited to 20 per account and 60 per address per 15 minutes, against guessing.

**Tokens and sessions.** Approval creates a named session ("bit 0.3.1 on hallelx2-mbp", method `device_code`), which Step 1b's device list shows and revokes.
- The access token (`lorx_at_`, an hour) is a `tokens` row tied to the session: it dies with the session.
- The refresh token (`lorx_rt_`) keeps the device signed in for 30 days from its last use, and at most `auth.device_session_max_days` (a year) from approval, after which the device must be approved again. It rotates on every use (atomically with the new pair) and belongs to a family.
  - Presented again within `auth.refresh_reuse_grace_secs` (30 s) of its use, it is taken for a concurrent retry: `invalid_grant`, nothing revoked. Later, it is taken for theft: the family and the session are revoked, so a stolen token dies the moment either party uses it after the other, and the owner's security log shows it.
  - A revoked token is simply invalid, never mistaken for a stolen one.
  - A disabled account cannot refresh.
  - Spent, expired and revoked tokens are deleted a day later.
- `POST /oauth/revoke` (RFC 7009) signs the device out; a password reset signs out every device with every other session.

**What a device may do:** push and pull code, open and update change requests, run reviews and ci and read their logs, read issues and releases. It sees the whole profile at `/me`, as the person at that machine. It can never change settings, secrets or access, manage tokens, create or delete repositories, or step up: those need a browser session.

**The OAuth endpoints** take form-encoded bodies (as RFC 6749 specifies) or JSON, need no CSRF header (they read no cookies), and answer errors in the RFC's own shape, `{ "error", "error_description" }`, which OAuth clients expect.

## SSH keys and signatures

Built in Step 1b (HAL-1485): public keys on accounts, and the "Verified" badge on commits and tags.

**Keys.**
- A key is for git over SSH (`auth`), for signing (`signing`), or `both`.
- A fingerprint is unique across the server, because a key that authenticates must name one account, and a signature must name one signer. Adding a key another account holds answers `key_in_use`.
- Accepted: Ed25519, ECDSA (P-256/384/521), RSA of at least 3072 bits, and the hardware-backed `sk-` forms.
- Anything that looks like a private key is refused before it is parsed any further. That covers OpenSSH, PEM, PKCS#8, PuTTY and SSH2 formats, and anything that parses as an OpenSSH private key. Such a key is never stored, logged or echoed; the answer is `422 private_key`.
- Adding a key needs step-up and emails the account's primary address. So does widening a key to git over SSH.
- Device approval adds the device's key for signing. A key the account already uses for SSH becomes `both`, and a key another account holds is left alone. A device that offers a key the server will not take (for example RSA 2048) still signs in, without it. One that offers a private key or garbage is refused.

**Verified.** Two steps, split by where they can run:
1. In the blocking code-reading layer (`signatures::check`), for each commit and annotated tag:
   - extract the signature and the exact bytes it covers (gix);
   - recognise the format;
   - for SSH signatures, verify it against the key embedded in the signature, in git's `git` namespace (a signature made for another namespace never counts).
2. In the API layer (`signatures::resolve`), batched per response: the fingerprint is looked up among registered keys. A signature is verified only when all of these hold:
   - it is valid;
   - the key is registered for signing;
   - the key's account has the committer's (or tagger's) email address, as a verified address or its no-reply address.

`signer` names the account only when the signature is verified. Nothing stops an account from registering somebody else's public key, so the key alone vouches for no one; the committer's address on the account does. Tag signatures, which never change for a tag object, are remembered by object id so tag listings do not re-verify them.

Otherwise `reason` says why not: `unknown_key`, `not_signing_key`, `email_mismatch`, `bad_signature`, `unsupported_format` (OpenPGP and X.509: Lorx holds no GPG keys yet) or `malformed`. Because this is resolved on every read, removing a key or changing its use shows at once.

**Tests** use keys from `ssh-keygen` and signatures from git itself (`gpg.format=ssh`), pushed over HTTPS. git's own `verify-commit` must agree with Lorx about which signatures are sound, a forged commit included.

## Sign in with GitHub

Built in Step 1a (HAL-1479). Offered when the server has a `[github]` OAuth app configured (`client_id`, `client_secret`; the callback URL is `<web_url>/api/v1/auth/github/callback`, so the browser returns to the same origin that started the flow and holds the `__Host-` cookie); `GET /auth/providers` tells the web app whether to show the button.

**The flow** is OAuth 2.0's authorization code flow with PKCE (S256), limited to 30 starts per address per 10 minutes. `GET /auth/github/start` stores the flow under the hash of a random `state`, bound to the browser by a cookie nonce, and redirects to GitHub; `GET /auth/github/callback` claims the flow once, from that browser only, within 10 minutes, so a replayed callback or one finished in another browser (login CSRF) is refused. The browser always lands on the web app, with `?error=<code>` if something went wrong (on `/register#signin` for sign-in), and every way out is audited with its reason. `return_to` is a path on this site only; parameters are added to its query, before any fragment.

**What happens depends on why the flow started:**
- **Sign in.** A GitHub user linked to an account signs in to it, with no password needed. A new one is sent to `/register?github_token=…#create` to confirm a username (GitHub's login is suggested, or a free variant of it) and, with `POST /auth/github/complete`, gets an account with GitHub's verified primary email, no password, and GitHub linked. That confirmation token works once, from the same browser, for 30 minutes.
- **Never link on a matching email.** If GitHub's email already belongs to an account, nothing is linked (`github_email_exists`): the person signs in to that account and links GitHub from settings (`intent=link`). Control of a GitHub account never becomes control of a Lorx account.
- **Link** adds a lasting way into the account, so it needs step-up (`&step_up=<id>` on the start URL, since a navigation cannot send headers) and emails the owner. The callback re-checks that the session that started it is still live, still this browser's, and its account enabled, so a link started before signing out never completes.
- **Step-up.** An account without a password proves it is them by going through GitHub (`intent=step_up`), which returns a step-up id for their session. Accounts with a password step up with it (`409 use_password`).

**Identities.** `GET /user/identities` lists linked providers; `DELETE /user/identities/{id}` (step-up) unlinks one, but never the account's last way to sign in (`409 last_sign_in_method` when there is no password and no other identity). Unlinking deletes first and then counts what is left, with the account's row locked on Postgres, so two unlinks at once cannot both succeed and leave no way in. `POST /auth/github/complete` re-checks that sign-up is open.

## Sign in with Google

Offered when the server has a `[google]` OAuth client configured (`client_id`, `client_secret`; the callback URL is `<web_url>/api/v1/auth/google/callback`, so the browser returns to the same origin that started the flow and holds the `__Host-` cookie). `GET /auth/providers` reports `google` beside `github`.

The flow matches GitHub: authorization code with PKCE (S256), a random `state` bound to the browser by a cookie nonce, 30 starts per address per 10 minutes, and a callback that claims the flow once. Google is OpenID Connect, so the start URL also sends a `nonce`, stored on the flow. The callback exchanges the code and validates the ID token against Google's JWKS: RS256 signature, issuer, audience (the client id), expiry, `azp` when present, and the nonce. The email must be present and `email_verified`. The Google `sub` is the identity's provider user id.

Sign-in, username confirmation (`/register?google_token=…#create`, `POST /auth/google/complete`), never linking on a matching email (`google_email_exists`), link, step-up, and unlink follow the GitHub rules. A confirmation token for one provider cannot finish the other.
