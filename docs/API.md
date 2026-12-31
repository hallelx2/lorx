# Lorx API

The contract between `lorx-server` and its three clients: the web app (`apps/site`), the mobile app (`apps/mobile`) and `bit`. It was derived on 2026-09-23 from the mock data every screen renders today (HAL-1455): the web app's 28 pages (`apps/site/src/module/app/behaviors/pages/*.js`) and the mobile fixtures (`apps/mobile/src/mock/*`). The rule for every endpoint here is that **swapping a screen's mock for the API does not change a pixel**. So response shapes follow what the screens render, with the contradictions in the mocks settled in [Decisions](#decisions-where-the-mock-data-disagreed).

Endpoints are grouped by the step that ships them, in build order (`docs/ARCHITECTURE.md`, Linear initiative "Lorx"). The OpenAPI document generated from the handlers (`crates/lorx-server/openapi.json`) is the authority for anything already built. This file is the plan for what is not built yet, and is updated as each step lands.

## Conventions

**Refs are query parameters.** Branch names contain `/` (`feature/login`), so a ref never appears as a path segment in the API: it is always `?ref=`, `?base=&head=` or `?name=`, URL-encoded. Web and mobile routes may show `/tree/feature/login/src/main.rs`; the client resolves the longest ref that exists, and the API sees `?ref=feature/login&path=src/main.rs`.

**Base URL.** `https://<host>/api/v1`. Git runs on the same host: `https://<host>/{owner}/{repo}.git` and `ssh://git@<host>/{owner}/{repo}.git`.

**Authentication.**
- **Web** uses a session cookie (`HttpOnly`, `Secure`, `SameSite=Lax`) and sends a CSRF token in `x-csrf-token` for unsafe methods.
- **`bit` and mobile** send `Authorization: Bearer <token>`: an access token from the device flow or passkey sign-in, refreshed with its refresh token.
- **Personal access tokens** (`lorx_pat_…`) and **agent tokens** (`lorx_ag_…`) also use `Bearer`. Every secret Lorx issues starts with `lorx_` and a kind (`pat`, `ag`, `rr` for runner registration, `scim`), followed by a checksum, so one secret-scanner rule catches all of them. The design's `lxr_` becomes `lorx_rr_`. Git over HTTPS takes any of them as the Basic auth password.
- **Risky actions require step-up.** The server answers `403 step_up_required` with a WebAuthn challenge, the client completes it with a passkey, then retries with `x-lorx-step-up: <id>`. A step-up is valid for 5 minutes and only for the session that made it.
- Until passkeys ship (Step 1b), step-up means re-entering the password, or a sign-in in the last 5 minutes.
- The rule for what counts as risky: **anything that could remove a protection or mint lasting access**, not only the protected action itself. Otherwise a hijacked session removes the rule first and then does the "protected" thing freely. The list:
  - **Merging:** merge into a protected branch, and arming auto-merge against one (see Step 3).
  - **Agents and devices:** approving an agent's push; approving a device.
  - **Rules and config:** creating, changing or deleting a branch rule; committing repo config directly to a protected branch.
  - **Repo lifecycle:** changing a repo's visibility, transferring, archiving or deleting it.
  - **Org settings:** SSO, SCIM and domain changes; org policy changes; member role changes and removals.
  - **Secrets and access:** secret changes, and access and agent-token changes.
  - **Your own credentials:**
    - creating or renewing a token;
    - adding an SSH key;
    - removing a passkey, turning off TOTP, regenerating recovery codes;
    - changing the password or the primary email.

**Errors.** Every error has one shape: `{ "error": { "code", "message", "request_id" } }`. `code` is stable and `request_id` matches the `x-request-id` header. Codes in use:
- `not_found`, `unauthenticated`, `forbidden`, `step_up_required`;
- `validation_failed` (with `fields: { name: message }`), `conflict`, `rate_limited` (with `retry_after`);
- `method_not_allowed`, `request_timeout`, `internal`.

A resource you may not see returns `404`, never `403`, so its existence does not leak.

**Ids and keys.**
- Database ids are ULIDs (26 characters).
- People address things by keys: `{owner}/{repo}`, change request `#42` (per repo), issue `LX-123` (per org key prefix), run `ci #319` (per workflow, with the workflow's prefix), agent session `7f3b` (a separate random 4-hex `key`, unique per repo, drawn again on collision and lengthened to 6 hex after repeated collisions; not derived from the ULID, whose leading characters are a timestamp).
- Every resource carries both `id` and its key.

**Time.** RFC 3339 UTC timestamps (`"2026-09-23T13:30:27Z"`). Clients render relative time ("12m", "Yesterday"); the server never sends it.

**Actors.** Anything that can act has one shape:

```json
{ "kind": "user" | "agent" | "review" | "integration" | "system",
  "id": "01J…", "username": "anna", "name": "Anna Okafor", "avatar_url": "https://…",
  "session": "7f3b" }
```

- `session` appears only for agents.
- `review` is the review engine and renders as "lorx review".
- `system` renders as "Lorx".

Authors, assignees, reviewers, whoever cancelled a run, and audit actors all use it.

**Viewer-relative fields** sit under `viewer` and are computed for the caller:
- `viewer.review_requested`, `viewer.is_author`, `viewer.subscribed`, `viewer.reactions`, `viewer.can: ["merge", "push", …]`;
- on change requests, `viewer.verdict` and `viewer.files_viewed`.

These replace the mocks' `tags: ["review", "mine"]` and `mine: 1`.

**Rich text.** Bodies are Markdown (`body`) with `@mention` and `LX-123` / `#42` autolinks. Activity lines are structured events (`{ "type": "pushed", "actor", "ref", "commits": [...] }`), never pre-rendered HTML. The mocks' `why: [[text, bold]]` and `line: [[text, style]]` arrays become event types the clients render.

**Logs** stream as lines of `{ "n": 12, "t": "…text…", "kind": "cmd" | "out" | "ok" | "err" | "dim" }`. Mobile's `TermLine` segments and the web's `<span class="d|ok|e">` both map onto `kind`.

**Pagination.** Cursor-based: `?limit=50&cursor=…`. Responses are `{ "items": [...], "next_cursor": "…" | null, "total": 128 }`. `total` appears where a screen shows a count ("Open 4", "All runs 1,902").

**Idempotency.** Mutations accept `Idempotency-Key`. Mobile needs this to queue inbox triage while offline.
- A key is scoped to (principal, method, path) and remembered for 24 hours.
- A repeat with the same body gets the first response replayed. A repeat with a different body gets `422 idempotency_key_reused`.
- Keys are never shared across callers.
- Responses that carry a secret shown once (tokens, recovery codes, SCIM tokens) are never stored. Replaying one answers `409 already_created` with the resource id, and the secret is not shown again.

**Live updates.** `GET /events` is Server-Sent Events, filtered by topic (`?topics=repo:lorx/lorx,cr:lorx/lorx#42,inbox,run:…`) and resumable with `Last-Event-ID`. Every event is `{ "id", "type", "at", "topic", "data" }`. Mobile also gets APNs/FCM pushes (Step 1b/3) and Live Activity pushes (HAL-1466).

## Resource model

| Resource | Key | Main fields | Screens |
|---|---|---|---|
| User | `username` | name, avatar, bio (≤160), location, timezone, website, commit_email, followers, following, pinned repos, contribution calendar, status | profile, settings-account, everywhere as an actor |
| Org | `handle` | display_name, description, website, billing_email, verified_domain, issue key prefix (`LX`), policies | org, settings-org |
| Team | `org/slug` | name, description, members, repo grants | org, settings-access |
| Repo | `owner/name` | description, website, topics, visibility, default_branch, license, languages, counts (stars, watchers, forks, commits, branches, tags, contributors, open CRs, open issues), features, merge settings, archived, deleted_at | repo, org, dashboard, settings-general, mobile repo |
| Ref | name | kind (branch or tag), target sha, protected, default, linked CR or agent session, latest run status | ref picker, branches, mobile repo |
| Commit | sha | message, author and committer (actor or git identity), time, parents, signature (verified, key fingerprint), stats | commits, compare, CR commits |
| Change request | `#n` | title, body, state (`open`, `draft`, `merged`, `closed`), author, head, base, stack (parent, children, position), linked issues, reviewers with verdicts, labels, checks summary, findings summary, mergeability, provenance, auto_merge | change-requests, change-request, compare, mobile list and cr |
| Review | id | reviewer (actor), verdict (`approve`, `comment`, `request_changes`), body, revision | CR |
| Comment | id | author, body, reactions, anchor (revision, path, line range) or general, outdated, thread, resolved | CR, issue |
| Finding | id | review_run, severity (`high`, `medium`, `low`), rule, path, line, message, suggestion `{ del: [lines], add: [lines] }`, state (`open`, `resolved`, `applied`), resolved_by, applied_commit | CR, dashboard, compare preflight |
| Issue | `LX-n` | title, body, state (`backlog`, `todo`, `in_progress`, `in_review`, `done`, `deployed`), priority (0 none, 1 urgent, 2 high, 3 medium, 4 low), author, assignee (actor), labels, cycle, project, milestone, estimate, primary repo, parent, sub-issues, linked CRs and runs, suggested branch, lifecycle timestamps | issues, issue, mobile issue |
| Project, Initiative, Milestone, Cycle | ids | health, progress, dates, lead, updates | projects (Step 6) |
| Workflow | name | file (`.lorx/ci.yml` or `.github/workflows/x.yml`), run prefix (`ci`, `R`, `N`), triggers | actions, workflows |
| Run | `ci #n` | workflow, number, status (`queued`, `running`, `ok`, `failed`, `cancelled`, `skipped` with a reason), trigger (`push`, `change_request`, `schedule`, `manual`), actor, commit, ref, timings (`queued_ms`, `started_in_ms`, `duration_ms`), cached steps, jobs graph (nodes and `needs` edges) | actions, run, CR checks, mobile run, Live Activity |
| Job and Step | id | name (matrix-expanded), status, runner, image, duration, needs, level, steps with log streams, annotations, artifacts | run |
| Runner | name | owner, labels, status (`busy`, `idle`, `offline`, `draining`), current job, version, last seen; hosted pools | settings-runners |
| Secret, Variable | name | scope (repo or org), jobs, branches, agents allowed, updated, last used; write-only value | settings-secrets |
| Branch rule | pattern | require_cr, required_checks, required_approvals, block_on_severity, dismiss_stale_approvals, linear_history, bypass, only_maintainers_merge | settings-rules |
| Agent session | `7f3b` | title, issue, status (`working`, `waiting`, `paused`, `done`, `stopped`), started_by, branch, base, sandbox image, scopes, expiry, op log, snapshots, changed files, approval request, resulting CR | agents, mobile agent |
| Notification | id | kind (`review`, `assigned`, `mention`, `ci`, `agent`, `release`, `watching`), reason, subject (a typed reference), actor, repo, title, summary, time, read, saved, done | inbox, app bar, mobile inbox, Needs you |
| Release | tag | name, notes by section, author, commit, since, prerelease, latest, assets, built_by run, deployed issues | releases |
| Webhook | id | url, events, active, last delivery; deliveries (14 days) | settings-webhooks |
| Session and device | id | name, method (`password`, `passkey`, `github`, `google`, `device_code`, `sso`), location, created, last used, current; push registration | settings-account, mobile profile |
| Token | id | kind (`pat` in Step 1a; `agent` and `scim` in Step 1c; `runner_registration` in Step 5, each added by that step's migration), name, scopes, repo scope, branch pattern, expiry, last used, prefix | settings-account, settings-access |
| Audit event | id | actor, action, kind, target, org, ip, request id, time | settings-org |

## Decisions where the mock data disagreed

1. **An issue has both `author` and `assignee`.** The mobile list uses `who` for the creator and the detail view uses `who` for the assignee, so both exist as separate fields. A change request likewise separates `author` from whoever requested your review.
2. **Issues belong to the org and carry a primary repo.** Keys come from the org's prefix (`LX-123`). `/{owner}/{repo}/issues/LX-123` resolves through the primary repo, and the repo's issue count covers issues whose primary repo it is. Cycles and projects are org-level (docs/ARCHITECTURE.md, "Lorx Projects").
3. **Priority uses one scale, 0 to 4:** 0 no priority, 1 urgent, 2 high, 3 medium, 4 low. The mobile sheet's four values omit 0.
4. **Sub-issues are full issues with a `parent`.** The display id `LX-131-1` in the mobile mock is dropped; sub-issues get their own keys.
5. **Workflows are `.lorx/ci.yml`**, a single file whose top-level keys are jobs (as the editor and templates show), plus `.github/workflows/*.yml` run through the compatibility layer (HAL-1508). The built-in review is a workflow named `review`; scheduled jobs inside `ci.yml` form a workflow named `nightly`. Run numbers count per workflow and carry its prefix: `ci #319`, `R-77`, `N-41`.
6. **The lorx review engine appears in two places:** as a run (`R-77`) and as a check on the change request. Both refer to the same review run id.
7. **Review verdicts are enums** (`approve`, `comment`, `request_changes`). Display strings belong to the clients.
8. **Draft is a change request state.** It is no longer a tag.
9. **Inbox kinds gain `release` and `watching`.** The mobile mock files a release under `mention`.
10. **Reactions are a fixed set:** `+1`, `-1`, `ship_it`, `eyes`, `heart`, `rocket`, `confused`, `laugh`. The designs show `+1` and "ship it".
11. **Snapshots are records**, not op-log text: `{ id: "s3", label, at, current, expires_at }`. They are kept for 7 days after the session ends.
12. **Agent session keys are random 4-hex values, unique within a repo** (see Ids and keys). The web mock's 7f3a/7f3b clash is a copy error in the mock, not a rule.
13. **Hosted runners are addressable** (`lorx-hosted-01`) while they run a job, and belong to a pool. Self-hosted runners are always addressable.
14. **Repo roles** are `read`, `triage`, `write`, `maintain`, `admin` everywhere. The org base role offers `none`, `read`, `write` (a subset, by design: triage and above are per-repo).
15. **Theme and diff preferences sync to the account**, as the copy promises. Recent searches stay on the device, as the copy says.
16. **Recovery codes number 10.** The mock generates 8.
17. **Auto-merge runs on the server**, stores its method and delete-branch choice, and can be cancelled. Arming it against a protected base needs step-up and is bound to the head sha at that moment.
18. **Deep links carry ids.** `lorx://run` becomes `lorx://lorx/lorx/actions/runs/ci/319` (workflow name, then number), and so on, using the same paths as `https://lorx.dev/…` share URLs, so universal links resolve both.

## Step 0: foundation

| Method | Path | Returns | Notes |
|---|---|---|---|
| GET | `/health` | `Health` (status, version, instance_id, uptime, database, storage) | 503 when degraded. **Built** (HAL-1473). |
| GET | `/me` | `Me` | 401 until Step 1a. **Built.** |
| GET | `/openapi.json` | the OpenAPI document | **Built.** |

Tables: `instance`.

## Step 1a: accounts, sessions and tokens

**Built (HAL-1478, HAL-1482, HAL-1433):**
- `/auth/csrf`, `/auth/signup`, `/auth/verify-email`, `/auth/resend-code`, `/auth/signin`, `/auth/signout`, `/auth/password/forgot`, `/auth/password/reset`;
- `/auth/step-up` (`{ password }` → `{ step_up_id, expires_at }`; the Step 1a form of step-up, replaced by the passkey ceremony in Step 1b);
- `/me` (sessions and tokens), `/user/security-events`;
- sign in with GitHub (HAL-1479): `/auth/providers`, `/auth/github/start` (`?intent=signin|link|step_up&return_to=`), `/auth/github/callback`, `/auth/github/complete`, `/user/identities` and `DELETE /user/identities/{id}`;
- sign in with Google: `/auth/google/start`, `/auth/google/callback`, `/auth/google/complete`; `GET /auth/providers` reports `google`;
- the device flow (HAL-1480): `/oauth/device/code`, `/oauth/token` (device-code and refresh-token grants), `/oauth/revoke`, `/device/{user_code}` with `/approve` and `/deny`. The OAuth endpoints answer errors in RFC 6749's shape, not Lorx's; see docs/ARCHITECTURE.md, "Device sign-in";
- `/user/tokens` (list, create), `/user/tokens/{id}/renew`, `DELETE /user/tokens/{id}` (HAL-1481). A repo scope names `{ "repo": "owner/name" }`; `{ "org": handle }` validates against organisations once Step 1c creates them. Tokens get 403 `session_required` on account management.

The OpenAPI document is the authority for their exact shapes. One addition to the table below: `GET /auth/csrf` → `{ token }`, the CSRF token for web clients (see docs/ARCHITECTURE.md, Accounts and sessions). GitHub sign-in, the device flow and tokens are still to come in this step.

| Method | Path | Request → Response | Screens |
|---|---|---|---|
| POST | `/auth/signup` | `{ kind: personal\|team, name, username, team_name?, email, password, plan: self\|cloud, accept_terms }` → 202 `{ pending_verification: true, email }` and the sign-up nonce cookie. No account exists yet | register |
| POST | `/auth/verify-email` | `{ email, code }` → `Me` and a session; creates the account. Works only in the browser that signed up. 409 `username_taken` / `email_taken` if someone verified first | register step 2 |
| POST | `/auth/resend-code` | no body → 202 (30 s cooldown, 5 codes per sign-up). Acts on this browser's pending sign-up | register |
| POST | `/auth/signin` | `{ username_or_email, password, remember }` → `Me` (Step 1b adds the `{ second_factor: [...] }` answer) | sign in |
| POST | `/auth/signout` | → 204 | app bar |
| POST | `/auth/password/forgot` | `{ email }` → 202 | sign in |
| POST | `/auth/password/reset` | `{ token, password }` → 204. Revokes every session and refresh-token family. Personal access tokens stay, and the email lists them so a compromised one can be revoked | reset page |
| GET | `/auth/github/start` | → 302 to GitHub | register, sign in |
| GET | `/auth/github/callback` | → 302 into the app | |
| GET | `/auth/google/start` | → 302 to Google | register, sign in |
| GET | `/auth/google/callback` | → 302 into the app | |
| POST | `/oauth/device/code` | `{ client_id, scopes, client: { name, version, host, os, arch } }` → `{ device_code, user_code: "WDJB-MJHT", verification_uri, interval, expires_in: 900 }` | `bit auth login`, mobile |
| POST | `/oauth/token` | device-code grant or refresh-token grant → `{ access_token, refresh_token, expires_in, scope }` | bit, mobile |
| GET | `/device/{user_code}` | → `{ client, requested_capabilities, cannot, asked_at, location }` | /device |
| POST | `/device/{user_code}/approve` | `{ ssh_signing_key? }` → 204. Needs step-up: the password in Step 1a, a passkey from Step 1b | /device |
| POST | `/device/{user_code}/deny` | → 204 | /device |
| GET | `/me` | `Me` (profile, emails, has_password, second_factors, identities) | everywhere |
| PATCH | `/user` | `{ name, username, bio, location, timezone, website, commit_email }` (a username change records a redirect) | settings-account #profile |
| PUT | `/user/avatar` | image (≥ 400×400) | settings-account |
| POST | `/user/password` | `{ current_password?, new_password }` (step-up). Revokes other sessions | settings-account #security |
| GET, POST | `/user/emails` | list; add `{ email }` (sends a code) | settings-account |
| POST | `/user/emails/{id}/verify` | `{ code }` | |
| POST | `/user/emails/{id}/primary` | (step-up) | |
| DELETE | `/user/emails/{id}` | not the primary | |
| GET, POST | `/user/tokens` | list; create `{ name, expires_in_days: 7\|30\|90\|365, repo_scope: { repo } \| { org } \| all_mine, permissions: { code, change_requests, issues, runs, releases: none\|read\|write, create_repos: bool } }` (`create_repos` lets it `POST /repos` under its own account; device sign-ins from `bit auth login` have it) → the token with `secret` (shown once) | settings-account #tokens |
| POST | `/user/tokens/{id}/renew` | → token (+30 days, same secret). Needs step-up and a session caller (a token cannot renew itself or another token). Total lifetime is capped at 1 year from creation | |
| DELETE | `/user/tokens/{id}` | → 204 | |
| GET | `/user/security-events` | own audit events | settings-account |

Tables:
- `user`, `email` (verified_at, primary), `password` (argon2id);
- `email_code`, `password_reset`;
- `identity` (github, google; SSO in Step 1c);
- `session` (method, name, ip, location, user_agent, last_used_at, remember, revoked_at);
- `refresh_token` (family, rotated_from, used_at);
- `device_authorization`;
- `token` (kind, hash, prefix, scopes, expires_at, last_used_at);
- `audit_event`.

## Step 1b: passkeys, two-factor and devices

| Method | Path | Request → Response | Screens |
|---|---|---|---|
| POST | `/user/passkeys/register/start`, `/finish` | WebAuthn ceremony → passkey | settings-account #security |
| GET | `/user/passkeys` | list | |
| PATCH, DELETE | `/user/passkeys/{id}` | rename, remove (step-up; not the last method) | |
| POST | `/auth/passkey/start`, `/finish` | passkey sign-in | sign in, mobile |
| POST | `/auth/signin/second-factor` | `{ method: totp\|passkey\|recovery, code \| assertion }` → `Me`; `/auth/signin` now answers `{ second_factor: [...] }` when two-factor is on | sign in |
| POST | `/auth/step-up/start`, `/finish` | → `{ step_up_id, expires_at }` | risky actions |
| POST | `/user/totp/start`, `/confirm` | enrol TOTP | |
| DELETE | `/user/totp` | (step-up) | |
| POST | `/user/recovery-codes` | regenerate (step-up) → `{ codes: [10 × "xxxxx-xxxxx"] }` | |
| GET | `/user/recovery-codes/status` | `{ total: 10, left: 8 }` | |
| GET, POST | `/user/keys` | **Built (HAL-1485).** SSH keys: `{ name, key, usage: auth\|signing\|both }` → `{ id, name, usage, algorithm, fingerprint, public_key, created_at, last_used_at }`. Adding needs step-up and emails the owner. 422 `private_key` when a private key is pasted (nothing stored), 409 `key_exists` / `key_in_use` (a key belongs to one account) | settings-account #keys |
| PATCH, DELETE | `/user/keys/{id}` | **Built.** Rename or change usage (allowing git over SSH on a key that did not have it needs step-up); remove | |
| GET | `/user/sessions` | `[{ id, name: "bit 0.3.1 on MacBook Pro", method, location, last_used_at, current }]` | settings-account, mobile profile |
| DELETE | `/user/sessions/{id}` | → 204 (its refresh family is revoked) | |
| POST | `/user/sessions/revoke-others` | → 204 | |
| POST | `/user/devices/push` | `{ platform: apns\|fcm, token, app_version, categories: { review, failed_runs, agent_approvals, mentions, live_activities } }` | mobile |
| DELETE | `/user/devices/push/{id}` | | |
| GET, PUT | `/user/preferences` | `{ theme, diff_view, tab_width, compact_lists, reduce_motion }` | settings-account #appearance |
| GET, PUT | `/user/notification-preferences` | `{ matrix: { kind: { email, phone } }, quiet_hours: { from, to }, email }` | settings-account #notifications |

Tables: `passkey`, `totp`, `recovery_code`, `ssh_key`, `push_device`, `user_preference`, `notification_preference`, `step_up`.

## Step 1c: organisations, teams, roles and SSO

| Method | Path | Request → Response | Screens |
|---|---|---|---|
| POST | `/orgs` | `{ handle, display_name }` | register (team), new |
| GET, PATCH | `/orgs/{org}` | profile, policies | org, settings-org #general, #policies |
| GET | `/orgs/{org}/members` | `[{ user, role: owner\|member, has_2fa, teams }]` | settings-org #people |
| POST | `/orgs/{org}/invites` | `{ username_or_email, role }` → invite (expires in 7 days) | |
| POST | `/orgs/{org}/invites/{id}/resend` | | |
| DELETE | `/orgs/{org}/invites/{id}` | | |
| POST | `/invites/{token}/accept` | | invite email |
| PATCH, DELETE | `/orgs/{org}/members/{username}` | change role, remove (revokes their tokens for the org), step-up | |
| GET, POST | `/orgs/{org}/teams` | teams | org, settings-access |
| PATCH, DELETE | `/orgs/{org}/teams/{team}` | | |
| PUT, DELETE | `/orgs/{org}/teams/{team}/members/{username}` | | |
| PUT, DELETE | `/repos/{owner}/{repo}/access/teams/{team}` | `{ role }` | settings-access |
| GET | `/repos/{owner}/{repo}/access` | `{ base_role, people: [{ user, role, via: direct\|team\|owner\|org }], teams, invites, agent_tokens, agents_need_human_approval }` | settings-access |
| PUT, DELETE | `/repos/{owner}/{repo}/access/people/{username}` | `{ role }` | |
| POST | `/repos/{owner}/{repo}/agent-tokens` | `{ name, branch_pattern, capabilities, expires: 24h\|7d\|30d\|session }` → token with `secret`, step-up | settings-access |
| DELETE | `/repos/{owner}/{repo}/agent-tokens/{id}` | | |
| GET, PUT | `/orgs/{org}/sso` (PUT needs step-up) | `{ idp, protocol: oidc\|saml, issuer, client_id, client_secret, metadata_url, required, last_test }` | settings-org #sso |
| POST | `/orgs/{org}/sso/test` | → `{ ok, error? }` | |
| GET | `/orgs/{org}/sso/callback` | IdP return | |
| POST | `/orgs/{org}/scim-token` | → `{ secret }` (shown once), step-up | |
| GET, POST, PATCH, DELETE | `/scim/v2/Users`, `/scim/v2/Groups` | SCIM 2.0 | IdP |
| POST | `/orgs/{org}/domains` | `{ domain }` → TXT record to add | |
| POST | `/orgs/{org}/domains/{domain}/verify` | | |
| GET | `/orgs/{org}/audit` | `?kind=access\|secrets\|rules&q=` → events | settings-org #audit |
| GET | `/orgs/{org}/audit/export` | JSONL (last 90 days) | |

Tables: `org`, `membership`, `invite`, `team`, `team_member`, `repo_grant`, `org_policy`, `sso_config`, `org_domain`, `scim_token`, `actor`.

## Step 2: push and pull, and code on real data

**Built:** git over HTTPS (HAL-1429, HAL-1431): `https://<host>/{owner}/{repo}.git` for clone, fetch and push with an access token as the password; see docs/ARCHITECTURE.md, "Git over HTTPS".

**Built:** git over SSH (HAL-1432): `git@<host>:{owner}/{repo}.git` (or `ssh://git@<host>:<port>/…`) with a key registered for `auth`, when `ssh.listen` is set. Repositories then carry `clone_urls.ssh`. See docs/ARCHITECTURE.md, "Git over SSH".

**Built:** push checks, ref history and push events (HAL-1491, HAL-1434); see docs/ARCHITECTURE.md, "Push checks, ref history and events".
- Ahead of Step 3: `GET /repos/{owner}/{repo}/refs/history` (every ref, or `?name=`).
- Ahead of Step 4: `GET/POST /repos/{owner}/{repo}/rules` and `PATCH/DELETE /repos/{owner}/{repo}/rules/{id}`, with the fields `pattern`, `block_force_push`, `block_deletion` and `require_change_request`. Step 4 adds required reviews and checks to the same rules.
- Tables: `branch_rules`, `ref_updates`, `events`, `event_consumers`.

**Built:** the code API (HAL-1492); see docs/ARCHITECTURE.md, "Reading code".
- `GET /repos/{owner}/{repo}/refs`, `/tree`, `/blob`, `/raw`, `/commits`, `/commits/{sha}`, `/compare` and `/blame`, as in the table below.
- Plus `GET /repos/{owner}/{repo}/stats`: commit count, branches, tags and the language breakdown. These are kept out of `GET /repos/{owner}/{repo}` so that call stays cheap.
- Differences from the table:
  - tree entries carry `sha` and `executable`, and `last_commit` is `{ sha, summary, author, at }`;
  - `commits/{sha}` and `compare` take `?file=` for one file's full hunks;
  - `refs` has no linked change request or run yet (Steps 3 and 5);
  - compare has no `mergeable` or `existing_cr` yet (Step 3);
  - diff files carry `large` (over 1 MB, no hunks), and lines carry `no_newline`. A diff lists at most 3,000 files; beyond that `files_truncated` is true;
  - blame follows renames, as `git blame` does;
  - commits (in lists, detail, compare, and the tree and blob headers) and annotated tags carry `signature`: `null` when unsigned, else `{ format: ssh|openpgp|x509, verified, reason, key_fingerprint, signer }` (HAL-1485; see docs/ARCHITECTURE.md, "SSH keys and signatures").
- Errors specific to reading code:
  - `404 ref_not_found` / `path_not_found`;
  - `409 empty_repository`;
  - `413 file_too_large`: blame over 1 MB, or `/raw` over 50 MB;
  - `503 too_expensive`: the server is saturated, or the read ran past its 25 s budget.
- Caches live in one table, `code_cache` (repository, kind, key with the commit id), rather than separate `tree_last_commit` and `language_stat` tables. Nothing in it can go stale, and entries unread for 30 days are swept.

**Built ahead of the rest of this step (HAL-1433):** `POST /repos` (without `ci_template`, which arrives with actions in Step 5), `GET` and `DELETE /repos/{owner}/{repo}`, `POST /repos/{owner}/{repo}/restore`, and `GET /users/{username}/repos`. Repositories carry `viewer.can` (`read`, `push`, `admin`) and `clone_urls.https`; the counts, languages and "on main" block arrive with the code API (HAL-1492).

| Method | Path | Request → Response | Screens |
|---|---|---|---|
| POST | `/repos` | `{ owner, name, description, visibility, init_readme, default_branch?, ci_template? }` → repo | new repository dialog, repo-new |
| POST | `/repos/import` | `{ owner, name, url, credentials? }` → import job (a notification on completion) | repo-new |
| GET | `/repos/{owner}/{repo}` | repo with counts, languages, clone URLs, latest release, "on main" block (ci, review, rules), setup checklist when empty, `viewer` (starred, watching, role) | repo, mobile repo |
| PATCH | `/repos/{owner}/{repo}` | settings (a visibility change needs step-up): name (rename redirects), description, website, topics, visibility, default_branch, features, merge methods, delete_branch_after_merge, auto_rebase_stacks, merge_queue | settings-general |
| DELETE | `/repos/{owner}/{repo}` | soft delete (30-day restore), step-up | settings-general |
| POST | `/repos/{owner}/{repo}/restore` | | |
| POST | `/repos/{owner}/{repo}/transfer` | `{ new_owner, confirm: "owner/repo" }`, step-up | |
| POST | `/repos/{owner}/{repo}/archive` | step-up | |
| GET | `/orgs/{org}/repos`, `/users/{username}/repos` | `?q&sort` → repos with `activity: [12 buckets]`, ci status | org, profile |
| GET | `/repos/{owner}/{repo}/refs` | `?kind=branch\|tag&q=&divergence=` → refs (protected, default, author, linked CR or session, latest run; `divergence=true` adds ahead and behind for the first 50 branches) | ref picker, mobile branches |
| GET | `/repos/{owner}/{repo}/tree?ref&path` | `{ commit, entries: [{ name, kind: file\|dir\|submodule\|symlink, size, last_commit: { sha, message, author, at } }], readme? }` | repo, code, mobile code |
| GET | `/repos/{owner}/{repo}/blob?ref&path` | `{ commit, path, size, lines, language, binary, truncated, text?, raw_url }` | repo, code |
| GET | `/repos/{owner}/{repo}/raw?ref&path` | raw bytes | |
| GET | `/repos/{owner}/{repo}/blame?ref&path` | ranges `[{ start, end, commit }]` | code |
| GET | `/repos/{owner}/{repo}/commits` | `?ref&path&author&cursor` → commits | commits, history |
| GET | `/repos/{owner}/{repo}/commits/{sha}` | commit with files and diff | commit |
| GET | `/repos/{owner}/{repo}/compare?base&head` | `{ ahead, behind, merge_base, commits, files, mergeable, existing_cr? }` | compare |
| PUT, DELETE | `/user/starred/{owner}/{repo}` | | repo header, mobile repo |
| PUT | `/repos/{owner}/{repo}/subscription` | `{ level: participating\|all\|failures_and_releases\|ignore }` | watch menu |
| POST | `/repos/{owner}/{repo}/forks` | `{ owner? }` → repo | fork |
| GET | `/repos/{owner}/{repo}/contributors` | | repo |

A **diff file** looks like `{ path, old_path?, status: added|modified|deleted|renamed, additions, deletions, binary, hunks: [{ header, lines: [{ kind: ctx|add|del, old, new, text, finding?: id }] }] }`. Large diffs return file stats first, and each file's hunks are fetched with `?file=`.

Tables: `repo` (and its redirects), `ref_update`, `star`, `subscription`, `fork`, plus caches (`tree_last_commit`, `language_stat`). Git data lives on disk under `data/repos/`.

## Step 3: live sync, change requests, conflicts, inbox

**Built:** live events (HAL-1495): `GET /events?topics=repo:<owner>/<name>,cr:<owner>/<name>#<n>` as Server-Sent Events, resumable with `Last-Event-ID`; see docs/ARCHITECTURE.md, "Live events".
- Each event's id is its outbox `seq`, its name its kind (`push`, `change_request_opened`, `change_request_updated`), and its data `{ seq, kind, repo, at, change, event }`. `change` is `created`, `deleted`, `forced` or `updated` for a push.
- `ready` comes first; `revoked` ends a stream whose access has gone.
- The user inbox topic and run topics arrive with the inbox (HAL-1500) and runs (Step 5).

**Built:** merging (HAL-1437): `POST …/crs/{n}/merge` `{ method: merge|squash|rebase, head_sha?, commit_title?, commit_message?, delete_branch }` → `{ merge_sha, method, branch_deleted }`; see docs/ARCHITECTURE.md, "Merging".
- 409 with a code: `conflicts` (the files in `fields.files`), `draft`, `moved`, `nothing_to_merge`, `rebase_conflicts`, `rebase_merge_commits` (the head holds a merge commit), `refused` (a branch rule), `change_request_closed`, `branch_missing`, `unrelated`.
**Built:** reverting (HAL-1499): `POST …/crs/{n}/revert` `{ title?, body?, draft }` → 201 with the new change request, from a branch `revert-<n>-<sha7>` (then `-2`, `-3`, … if taken) with one commit that takes back what the merge brought in. The original's timeline gets `revert_opened { number, branch }`.
- 409 with a code: `not_merged`, `revert_unknown` (an old merge whose change was not recorded), `revert_conflicts` (later changes to the same lines; the files in `fields.files`), `nothing_to_revert` (the base no longer holds it), `branch_missing`, `refused` (a branch rule on the new branch), `moved`.
**Built:** importing GitHub pull requests (HAL-1594): `POST …/import/change-requests` `{ provider: "github", items: [...] }` (the owner only, up to 50 per request). Each pull request becomes a change request of the same number with its state, dates, reviews and comments; its head must first be pushed to `refs/imported/pull/<n>/head`, which only the owner may create and nothing may move or delete. Every change request, comment, review and timeline entry carries `imported { provider, login, profile_url, from }` when it came from GitHub. `bit import github owner/repo` does all of it.

**Built:** GitHub App CI bridge: `PUT/GET/DELETE /repos/{owner}/{repo}/github` links a Lorx repository to a GitHub repository, and `POST /github/app/webhook` receives the App's signed `push` and `pull_request` deliveries. See [docs/GITHUB_CI.md](GITHUB_CI.md).

**Built:** auto-merge (HAL-1499):
- `PUT …/crs/{n}/auto-merge` `{ method, delete_branch, commit_title?, commit_message? }` arms it, and `DELETE` disarms it. Both return the change request, which now carries `auto_merge { method, delete_branch, commit_title, commit_message, enabled_by, enabled_at }`.
- It merges on the server, as the one who armed it, once the request is ready and merges cleanly, with no client connected. If it can merge right away, it does before the `PUT` answers.
- Timeline entries: `auto_merge_enabled { method, delete_branch }` and `auto_merge_disabled { reason }`. The reason is `cancelled`, `closed`, or the refusal that means it can never merge as armed.
- Restacking dependents arrives with stacks (HAL-1499).

**Built:** mergeability and conflicts (HAL-1497); see docs/ARCHITECTURE.md, "Mergeability and conflicts".
- The full change request carries `mergeable: { state: unknown|clean|conflicts|unrelated, conflicts, checked_at }` for open requests, and a `change_request_mergeability` event follows each new answer.
- `GET …/crs/{n}/conflicts` → `{ head_sha, base_sha, state, files: [{ path, base, ours, theirs, merged, hunks, binary, too_large }] }`.
- `POST …/crs/{n}/resolve` `{ head_sha, base_sha, files: [{ path, content } | { path, take: ours|theirs|base } | { path, delete: true }], message? }` → `{ commit }`. 409 `moved` when a branch moved since; 422 when a conflicting file is left unresolved, a non-conflicting one is named, or markers remain.

**Built:** comments and reviews on change requests (HAL-1436); see docs/ARCHITECTURE.md, "Comments and reviews".
- `GET/POST …/crs/{n}/comments` (`{ body, anchor?: { revision?, path, side?: new|old, line, end_line? } }`), `POST …/comments/{id}/replies`, `PATCH/DELETE …/comments/{id}`, `POST …/comments/{id}/resolve` and `/unresolve`, `GET/POST …/crs/{n}/reviews` (`{ verdict: approve|request_changes|comment, body, comments: [{ body, anchor }] }`).
- A thread carries `anchor` (where it was written), `position` (where those lines are in the latest revision) and `outdated`.
- Reactions and viewed files are still to come.

**Built:** change requests (HAL-1435); see docs/ARCHITECTURE.md, "Change requests".
- `GET/POST /repos/{owner}/{repo}/crs`, `GET/PATCH /repos/{owner}/{repo}/crs/{n}`, `POST …/crs/{n}/close` and `/reopen`, `GET …/crs/{n}/files` (`?revision=`, `?since_revision=`, `?file=`) and `GET …/crs/{n}/commits`, as in the table below.
- Differences from the table so far:
  - opening takes `{ base?, head, title, body, draft }` (reviewers, stacks, labels and assignees arrive with their issues);
  - the full request carries `revisions` and `timeline` but not yet reviewers, checks, findings or mergeability;
  - `files/viewed`, comments, reviews, conflicts, merge, auto-merge and revert are still to come.
- 409 `change_request_exists` when one is already open for the same head and base (the message names it). 422 when a branch is missing, the two are the same, they share no history, or the head has nothing new.
- Tables: `change_requests`, `cr_revisions`, `cr_events` (the timeline).

| Method | Path | Request → Response | Screens |
|---|---|---|---|
| GET | `/events` | SSE, topics as above | every live screen |
| POST | `/repos/{owner}/{repo}/refs/restore?name` | `{ to: sha }` from the ref history | branches, timeline |
| GET | `/repos/{owner}/{repo}/refs/history?name` | ref updates (forced flag, pusher) | |
| GET | `/repos/{owner}/{repo}/crs` | `?state=open\|draft\|merged\|closed&author&review_requested=me&q&sort=new\|old\|updated&cursor` → `{ items, totals: { open, merged, closed } }` | change-requests, mobile list |
| POST | `/repos/{owner}/{repo}/crs` | `{ base, head, title, body, reviewers, draft, stack: bool }` → CR (or the stack) | compare |
| GET | `/repos/{owner}/{repo}/crs/{n}` | full CR: timeline, reviewers and verdicts, checks, findings summary, mergeability with blocking reasons, provenance, stack, viewer | change-request, mobile cr |
| PATCH | `/repos/{owner}/{repo}/crs/{n}` | title, body, draft, base, labels, assignee, reviewers | |
| GET | `/repos/{owner}/{repo}/crs/{n}/files` | diff files `?revision=&since_revision=` | files tab |
| PUT, DELETE | `/repos/{owner}/{repo}/crs/{n}/files/viewed` | `{ path, blob_sha }` | files tab |
| GET | `/repos/{owner}/{repo}/crs/{n}/commits` | commits | commits tab |
| POST | `/repos/{owner}/{repo}/crs/{n}/comments` | `{ body, anchor?: { revision, path, side, line, end_line } }` | conversation, files |
| POST | `/repos/{owner}/{repo}/crs/{n}/comments/{id}/replies` | | |
| POST | `/repos/{owner}/{repo}/crs/{n}/comments/{id}/resolve` | | |
| PUT, DELETE | `/reactions/{subject}` | `{ reaction }` | |
| POST | `/repos/{owner}/{repo}/crs/{n}/reviews` | `{ verdict, body }` | review sheet |
| GET | `/repos/{owner}/{repo}/crs/{n}/conflicts` | `[{ path, base, ours, theirs, hunks }]` | conflict editor |
| POST | `/repos/{owner}/{repo}/crs/{n}/resolve` | `{ head_sha, files: [{ path, content }] }` → merge commit | conflict editor, `bit resolve` |
| POST | `/repos/{owner}/{repo}/crs/{n}/merge` | `{ method: squash\|merge\|rebase, commit_title?, delete_branch: true, restack_dependents: true }` → `{ merge_sha, restacked: [#43], issues_moved }` (step-up for protected bases) | merge sheet, mobile slider |
| PUT, DELETE | `/repos/{owner}/{repo}/crs/{n}/auto-merge` | `{ method, delete_branch }`. Arming against a protected base needs step-up at arming time, because the later merge runs on the server where no assertion is possible. The arming records the head sha it was approved for; any new push to the head disarms it | "Merge when ready" |
| POST | `/repos/{owner}/{repo}/crs/{n}/revert` | → the new CR | merged CR |
| POST | `/repos/{owner}/{repo}/crs/{n}/close`, `/reopen` | `{ reason? }` | |
| PUT, DELETE | `/repos/{owner}/{repo}/crs/{n}/subscription` | | |
| GET | `/notifications` | `?kind&unread&saved&done&cursor` → `{ items, counts: { all, review, assigned, mention, ci, agent, release, watching, saved, unread } }` | inbox, mobile inbox |
| PATCH | `/notifications/{id}` | `{ read?, saved?, done? }` | |
| POST | `/notifications/bulk` | `{ ids \| filter, set: { read?, done? } }` | done all, mark all read |
| GET | `/dashboard` | `{ greeting_counts, needs_you, my_work, favourites, activity, cycle, running }` in one call, as mobile home needs | dashboard, mobile home |
| POST | `/dashboard/needs-you/{id}/dismiss` | | |
| PUT | `/user/favourites` | ordered repo list | mobile home |

Tables: `change_request`, `cr_revision`, `cr_stack`, `reviewer`, `review`, `comment`, `reaction`, `file_viewed`, `timeline_event`, `mergeability`, `auto_merge`, `notification`, `thread_subscription`, `favourite`, `event_log` (durable, for SSE resume).

## Step 4: repo configuration and review

| Method | Path | Request → Response | Screens |
|---|---|---|---|
| GET | `/repos/{owner}/{repo}/config` | effective `.lorx/review.yml` and `.lorx/ci.yml`, validation problems | settings-rules, workflows |
| POST | `/repos/{owner}/{repo}/config/changes` | `{ files: { path: yaml }, message, target: branch_cr\|direct }` → CR, or a commit when the caller may bypass (`direct` to a protected branch needs step-up) | settings-rules, workflows editor |
| POST | `/config/validate` | `{ kind: review\|ci, yaml }` → problems `[{ level, line, col, message }]`, plan facts | editors, `bit config check` |
| GET, POST | `/repos/{owner}/{repo}/rules` | branch rules (creating one needs step-up) | settings-rules |
| PATCH, DELETE | `/repos/{owner}/{repo}/rules/{id}` | step-up; re-evaluates open CRs | |
| POST | `/repos/{owner}/{repo}/rules/{id}/dry-run` | `{ cr }` → mergeable and reasons | settings-rules |
| GET | `/repos/{owner}/{repo}/crs/{n}/findings` | findings with anchors | CR |
| POST | `/repos/{owner}/{repo}/crs/{n}/findings/{id}/apply` | → commit sha (and ci restarts) | CR |
| POST | `/repos/{owner}/{repo}/crs/{n}/findings/{id}/resolve` | | CR |
| POST | `/repos/{owner}/{repo}/crs/{n}/findings/{id}/explain` | → reply comment | CR |
| POST | `/repos/{owner}/{repo}/review/preflight` | `{ base, head }` → review run | compare |
| POST | `/review` | local diff from `bit review` → findings | bit |

Tables: `branch_rule`, `required_check`, `codeowner_cache`, `review_run`, `finding`, `review_rule_stat`.

## Step 5: actions

| Method | Path | Request → Response | Screens |
|---|---|---|---|
| GET | `/repos/{owner}/{repo}/workflows` | workflows with run counts | actions sidebar, workflows |
| GET | `/repos/{owner}/{repo}/runs` | `?workflow&status&ref&q&cursor` → runs, weekly stats (runs, median, p95, median start, cache hit, saved) | actions |
| POST | `/repos/{owner}/{repo}/runs` | `{ workflow, ref }` → run (manual trigger) | "Run ci on main" |
| GET | `/repos/{owner}/{repo}/runs/{workflow}/{n}` (`{workflow}` is the workflow **name**: `ci`, `review`, `nightly`; the prefix `R` or `N` is display only, so R-77 is `/runs/review/77`) | run with graph (jobs as nodes, `needs` as edges, levels), annotations, artifacts, provenance | run, mobile run |
| POST | `/repos/{owner}/{repo}/runs/{workflow}/{n}/cancel` | (no-op once finished) | run |
| POST | `/repos/{owner}/{repo}/runs/{workflow}/{n}/rerun` | `{ jobs: all\|failed }` (failed includes dependents) | run, dashboard |
| GET | `/repos/{owner}/{repo}/jobs/{id}/logs` | `?step&after_line`, then SSE while running | run |
| GET | `/repos/{owner}/{repo}/runs/{workflow}/{n}/logs.zip` | all logs | run |
| GET | `/repos/{owner}/{repo}/artifacts/{id}` | download | run |
| GET | `/repos/{owner}/{repo}/secrets`, `/repos/{owner}/{repo}/variables`, `/orgs/{org}/secrets` | lists (metadata only, never values) | settings-secrets |
| GET, PUT, DELETE | `/repos/{owner}/{repo}/secrets/{name}` | `{ value?, jobs, branches, agents }`; values are write-only | settings-secrets |
| GET | `/repos/{owner}/{repo}/secret-access-log` | grants and denials (7 days) | settings-secrets |
| GET, PUT, DELETE | `/repos/{owner}/{repo}/variables/{name}` | | settings-secrets |
| GET, PUT, DELETE | `/orgs/{org}/secrets/{name}` | `{ repos, jobs, branches }` | settings-secrets |
| GET | `/repos/{owner}/{repo}/runners`, `/orgs/{org}/runners` | runners, hosted pools, routing rules, images | settings-runners |
| POST | `/runners/registration-tokens` | `{ scope, os, labels }` → `{ token: "lorx_rr_…", expires_in: 3600 }` | register runner |
| PATCH | `/runners/{id}` | `{ draining }` | |
| DELETE | `/runners/{id}` | | |
| POST | `/runner/v1/register`, `/lease`, `/heartbeat`, `/logs`, `/complete`, `/artifacts` | runner protocol (runner token auth) | lorx-runner |
| POST | `/ci/import` | `{ github_yaml }` → `{ lorx_yaml, mapping, warnings }` | workflows #import, `bit ci import` |
| GET, POST | `/repos/{owner}/{repo}/webhooks` | `{ url, secret?, events }` | settings-webhooks |
| PATCH, DELETE | `/repos/{owner}/{repo}/webhooks/{id}` | | |
| GET | `/repos/{owner}/{repo}/webhooks/{id}/deliveries` | deliveries (14 days) | |
| POST | `/repos/{owner}/{repo}/webhooks/{id}/deliveries/{d}/redeliver` | | |
| POST | `/repos/{owner}/{repo}/webhooks/{id}/ping` | | |
| GET, POST | `/repos/{owner}/{repo}/releases` | `{ tag, from, name, notes?, generate_notes, prerelease, build_assets }` | releases |
| PATCH | `/repos/{owner}/{repo}/releases/{tag}` | | |
| GET | `/repos/{owner}/{repo}/agent-sessions` | sessions | agents, repo count |
| POST | `/repos/{owner}/{repo}/agent-sessions` | `{ issue, instructions, from_ref, stop_after_hours, capabilities }` | "Hand it to an agent" |
| GET | `/repos/{owner}/{repo}/agent-sessions/{id}` | session, op log, snapshots, changes, approval request | agents, mobile agent |
| POST | `/repos/{owner}/{repo}/agent-sessions/{id}/{approve\|pause\|resume\|takeover\|stop}` | approve needs step-up; takeover returns `bit session attach 7f3b` | agent |
| POST | `/repos/{owner}/{repo}/agent-sessions/{id}/messages` | `{ text }` (ask for changes) | agent |
| POST | `/repos/{owner}/{repo}/agent-sessions/{id}/snapshots/{s}/restore` | | agent |

Live: run and job status, log lines, runner status, pool counts, agent ops. Mobile Live Activity pushes carry `{ headline, where, commit, label, pct, chip, jobs, done, started_at }` (HAL-1466).

Tables:
- `workflow`, `run`, `job`, `step`, `log_chunk` (logs themselves live in object storage), `annotation`, `artifact`, `cache_entry`;
- `runner`, `runner_pool`, `routing_rule`, `vm_image`;
- `secret` (wrapped data key, ciphertext), `variable`, `secret_access`;
- `webhook`, `webhook_delivery`;
- `release`, `release_asset`;
- `agent_session`, `agent_op`, `agent_snapshot`.

## Steps 6 and 7

Lorx Projects (issues, cycles, projects, initiatives, milestones, updates, with issue state driven by git events) and deploy integrations are specified when those steps start. The issue fields above are already the ones the planning screens use, so the Step 3 inbox and the mobile issue screen can move to real data without waiting for the rest of Step 6.
