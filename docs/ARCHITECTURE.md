# Lorx architecture

Lorx (bithob) is a code forge: hosting, change requests, an actions engine and an automatic review engine. `bit` is its command line.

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
- `bit run <workflow>` executes the same planner and runner locally, so "works on my machine" and "works in CI" are the same code path.
- Isolation: containers first, Firecracker microVMs for untrusted forks.

## Review engine

- Triggered by `ChangeRequestOpened` / `ChangeRequestUpdated`, and locally by `bit review`.
- Inputs: the diff, the files it touches, repository conventions (`.lorx/review.yml`, `AGENTS.md`), and prior review threads.
- Output: inline comments with severity, plus a check status that branch protection can require.
- Runs as a first-class check, alongside workflows, not a bolt-on bot.

## Actions: speed and config

- Warm Firecracker microVMs restored from memory snapshots: sub-second job start.
- Runners sit next to git storage: checkout is a local copy-on-write, not a network clone.
- Content-addressed step cache: hash of (files, command, env) that already passed is skipped.
- Dependency caches on local NVMe; path-aware triggering runs only affected jobs.
- One file, `.lorx/ci.yml`. Top-level keys are jobs, a bare string is a `run`, toolchains and caches are inferred from lockfiles. `bit run`, `bit ci check`, `bit ci import` (from GitHub Actions).

## Reliability

Replicated repo storage (3 replicas, push acknowledged on quorum). The git data path is independent of the API and web UI. Jobs are leased with heartbeats and requeued when a runner dies.

## The bit CLI

Single static binary. Reads (clone, fetch, status, diff, log) go through `gix`; push, merge and rebase go through system git until gix supports them (gix 0.87.1, checked 2026-09-22: push, merge and rebase still unchecked in crate-status.md). Requires git 2.x.

## Agent-native layer

Instant copy-on-write workspaces, automatic snapshots with an undoable operation log, provenance per change (agent, model, session, task, approver), `--json` everywhere, scoped short-lived agent tokens (repo, branch pattern, path, action), first-class conflicts and semantic merge, code search and symbol APIs without cloning, pre-push verification, leases for coordination, stacked changes with stable change IDs. Stored in git (trailers, `refs/lorx/*`) so plain git clients stay compatible.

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
- Signing up with a verified address answers like success and emails the owner instead, at most once an hour per address.
- Resend-code and forgot-password always answer 202, send their mail in the background, and set the same cookies whichever branch ran.
- Verify-email gives one answer to every request whose browser nonce does not match (see below), so it reveals nothing about an address.

**Codes are bound to a browser.** An emailed code works only together with a nonce cookie set in the browser that asked for it: by sign-up, resend-code, or a sign-in to an unverified account. This closes account pre-hijacking. Without it, someone could register your address with a password they know, and you would verify their account from your inbox and step into an account they can still sign in to. On top of that:
- signing up again with an address held only by an unverified account replaces that account;
- unverified accounts are deleted after `auth.unverified_ttl_days` (7).

**Codes and reset links.**
- A code attempt is counted atomically, once the nonce matches, so parallel guesses cannot beat the 5-attempt cap, and nobody without the nonce can burn someone else's code.
- A reset token is claimed by a conditional update, so it works once. The new password is checked against the policy before the link is used up.
- A completed reset retires every other outstanding link and revokes every session.
- Forgot-password sends at most one email per address per minute, quietly: nobody can block a reset with a 429.

**Rate limits.**
- **Per IP:** fixed windows, in memory, swept once a minute.
- **The client IP:** the connection's address. Behind `auth.proxy_hops` trusted proxies, it is instead the `X-Forwarded-For` entry those proxies appended (counted from the right), validated as an IP. Entries further left are whatever the client sent, and are ignored.
- **Per account:** the wrong-password lockout keys on the account itself, whichever name was typed. Browsers holding a signed known-device cookie for that account are exempt, so an attacker hammering an account slows themselves down but cannot lock its owner out.
- **The signing secret:** `secret_key`, or `<data_dir>/secret.key` generated on first start.

**Audit.** Every auth request writes exactly one row to `audit_events`, carrying the request id: the handler's own event, or `auth.<endpoint>_rejected` (with the status and error code) from `audit::fallback` when the request was refused first (rate limit, CSRF, validation). The table is append-only; a background job deletes rows older than `auth.audit_retention_days` (365 by default). You can read your own events at `GET /api/v1/user/security-events`.

**Mail.** `mail.provider` is `log` (the default for self-hosting) or `resend` (`mail.resend_api_key`, `mail.from`). Links in emails point at `web_url`.
