# Deploying Lorx

## Now: a Compute Engine VM (HAL-1544)

Since 2026-09-25, `lorx serve` runs on a Google Compute Engine VM, paid from Google Cloud credits. On 2026-11-14 it moved from the `hallelx2` project to `mbprep-selfhosted`, and its runners to `vectorless-prod`, where the credits and the CPU quota are (HAL-5708):

```
browser ──> lorx.space (Cloudflare Worker `lorx-site`: the web app)
                │  /api/v1/* proxied, with the client's address and the relay key
                ▼
git, bit ──> api.lorx.space / git.lorx.space ──> Caddy (TLS) ──> lorx serve on 127.0.0.1:4040
git over SSH ──> git.lorx.space:22 ─────────────────────────────> lorx serve (russh)
```

**The machine.**
- It is `lorx-1`, an `e2-small` (2 vCPU burst, 2 GB) in `europe-west1-b`, project `mbprep-selfhosted`, billed to the billing account `01313E-FECB8D-0EF60D` (account `halleluyah@mbprep.app`).
- Its static address is `34.77.184.148`. Until 2026-11-14 it was `34.38.40.99`, in `hallelx2`.
- It was moved whole: images of the old boot and data disks became new disks, so the database, the repositories, `secret.key`, the instance id and the TLS certificates came across unchanged.
- It runs Debian 13, with git built from source at the laptop's version, since the server needs a recent `git replay`, and Caddy from Caddy's own repository.
- Data (the SQLite database, repositories, `secret.key`) is on its own 30 GB disk, `lorx-1-data`, mounted at `/var/lib/lorx`, with daily snapshots kept for 7 days.
- The nine snapshots the old project held were copied here on 2026-11-14, as `hallelx2-<original name>` with the label `moved-from=hallelx2`. Nothing of Lorx's is left in `hallelx2`.
- The budget alert (`Lorx VM: credits running down`, at $30, $48 and $60 of spend before credits) belongs to the old billing account and does not cover `01313E-FECB8D-0EF60D`. A budget for the new account is HAL-5680.

**Addresses.**
- The web app is `https://lorx.space` (and `www.`). Docs are `https://docs.lorx.space`, served at the root of that host. The bit installers are `https://bit.lorx.space/install.sh` and `https://bit.lorx.space/install.ps1`; `https://lorx.space/install.sh` and `install.ps1` still serve the same files. `https://bit.lorx.space/` redirects to `https://lorx.space/bit`. Old `https://lorx.space/docs` URLs, including `.md` pages, redirect permanently to `docs.lorx.space`.
- The API, clone URLs and `bit` use `https://git.lorx.space` (`public_url`). The web app calls `https://api.lorx.space` (`LORX_API_ORIGIN` in `apps/site/wrangler.jsonc`). Both reach the same server.
- git over SSH is `git@git.lorx.space:<owner>/<repo>.git`, on port 22.
- DNS for lorx.space is at Cloudflare (account `Oludeledarasimi5@gmail.com's Account`, nameservers `dolly` and `yichun.ns.cloudflare.com`, since 2027-01-01, #160); Spaceship is the registrar. `git.` and `api.` are plain records (not proxied, TTL 300). `lorx.space`, `www.`, `docs.` and `bit.` are the Worker's custom domains, which Cloudflare manages.
- DNSSEC: the zone signs, but its DS record (key tag 2371) came off at Spaceship for the 2027-01-01 move, so resolvers do not check it until the record is added again (#160). Spaceship's API has no DNSSEC endpoint (read 2026-11-14), so changing the DS record is a dashboard step. Before moving the zone to other nameservers, remove the DS record first and wait out its 15-minute TTL. A new zone gives no address for the Worker's custom domains until Cloudflare marks it active, so expect the website to be unreachable for some visitors for a few minutes. The hallelx2.com names (`lorx.`, `git.lorx.`, `api.lorx.`, at Hostinger) still work. When the address changes, move `git.` and `api.` in both zones.

**The client's address.**
- lorx serve takes the last `X-Forwarded-For` entry (`auth.proxy_hops = 1`), and Caddy sends exactly one.
- A request carrying the web app's relay key keeps the address the web app names in `X-Lorx-Client-Address`, which must be a valid IP. A keyed request without one is refused (`500 relay_misconfigured`).
- The web app takes that address from `CF-Connecting-IP` (`LORX_CLIENT_ADDRESS_HEADER`), which Cloudflare's edge sets; a request that brings its own is refused there (error 1000).
- It is not sent in `X-Forwarded-For` alone, because Cloudflare appends an entry of its own to that header on every request a Worker makes. A keyed request with no `X-Lorx-Client-Address` may still use a single-address `X-Forwarded-For`, for a web app not behind such a platform.
- Anything else gets the address Caddy saw connect, whatever it claimed.
- The key never reaches lorx serve. See `deploy/gcp/Caddyfile`.
- Measured 2026-09-25 with failed sign-ins, which record the address:
  - no key and a forged address: the real one was recorded;
  - key and an address: that address;
  - key and a garbage address: 500;
  - wrong key: the real address.
- Measured again 2026-11-15, through the Worker and directly, with rejected sign-ins:
  - through lorx.space with `X-Forwarded-For`, `X-Real-IP`, `True-Client-IP`, `Forwarded` and `X-Lorx-Client-Address` all forged: the real address was recorded;
  - key and `X-Lorx-Client-Address`: that address, whatever `X-Forwarded-For` said;
  - key and a single-address `X-Forwarded-For` only: that address;
  - key and a garbage address, or key and only an appended `X-Forwarded-For` list: 500;
  - no key and forged headers: the real address.

**The relay key.** The web app proves its forwarded address with `LORX_RELAY_KEY`: a secret on the `lorx-site` Worker, in `~/.config/lorx/relay.env` on the laptop, and in `/etc/caddy/lorx.env` (0600) on the VM, where Caddy reads it. Caddy runs without `--environ` (Debian's unit prints the environment to the journal), its admin API is a root-only unix socket, and its running config is never saved to disk (`deploy/gcp/caddy-override.conf`). The key was rotated on 2026-09-25 after the first deploy logged it this way; the journal was purged. To rotate it:
1. write a new value to `relay.env` (`LORX_RELAY_KEY=`, 32+ characters of `[A-Za-z0-9_-]`);
2. set it on the Worker, reading it from the file (in `apps/site`: `wrangler secret put LORX_RELAY_KEY`, with the value on stdin). A secret takes effect at once, with no redeploy;
3. run `deploy/gcp/deploy.sh`.

Between steps 2 and 3, web requests carry a key Caddy does not know yet, so they count as coming from Cloudflare's address and share its rate limits for a minute.

**The web app.** `apps/site` is a Next.js app built for Cloudflare Workers with OpenNext, as the Worker `lorx-site` in `Oludeledarasimi5@gmail.com's Account` (#160). That account is on Workers Paid: the free plan stops a page at 50 outgoing requests, which broke Home for accounts with many repositories (#155). It was in `Halleluyah@mbprep.app's Account` until 2027-01-01 (HAL-5745), and a Vercel project in a personal team until 2026-11-15.
- Deploy it from `apps/site` with `bun run cf:deploy`, signed in to that account with wrangler. `wrangler.jsonc` pins the account id, so a login for another account fails instead of deploying elsewhere. `bun run cf:preview` runs the same build locally, and passes `--infer-origin-from-routes=false` so a request's Host header reaches the Worker. Without that, local preview rewrites every Host to `lorx.space`.
- Pages rendered at build time (marketing, docs, `llms.txt`) are served from the Worker's static assets. The docs read their Markdown from disk only at build time; a Worker has no disk.
- `public/` is served by Cloudflare before the Worker runs, so headers for files in it go in `public/_headers`, not only in `next.config.ts`.
- `LORX_API_ORIGIN` and `LORX_CLIENT_ADDRESS_HEADER` are in `wrangler.jsonc`. `LORX_RELAY_KEY` is the Worker's one secret.
- OpenNext is pinned to 1.20.11, the newest release that accepts Next 16.3.8. Upgrade the two together, then run `bun run test:worker-query` on the built Worker: OpenNext before 1.20.10 cut query values at `#` and `&` (#169).

**Identity.** The VM runs as `lorx-vm@mbprep-selfhosted.iam.gserviceaccount.com`, which has no roles in its own project; in `vectorless-prod` it holds only `lorxRunnerStarter`, on `lorx-runner-*` machines. Anything on the VM can get that account's token, so it gets exactly what it needs; HAL-1548 grants it its own secrets. It is not the default compute account, which holds Editor on the project.

**Admin access.** Only through Google's IAP (`gcloud compute ssh lorx-1 --tunnel-through-iap --ssh-flag="-p 2222"`). The admin sshd listens on 2222, which the firewall opens to IAP's range alone. Port 22 belongs to git over SSH.

**Runners.** CI runs on `lorx-runner-2` (`c2d-standard-8`) and `lorx-runner-3` (`c2d-standard-4`) in project `vectorless-prod`, Debian 13 machines with no service account, which stay stopped until work arrives. They are in a project of their own because each project's quota is 12 vCPUs in all regions, and `mbprep-selfhosted` had 3 to spare (HAL-5708). Before the move they were two `e2-standard-8` in `hallelx2` (HAL-2254; measured in HAL-1624, a warm `test` job takes 4 minutes there against 11½ on an `e2-standard-2`, and a stopped machine costs only its 100 GB disk). Their git is built from source at production's version (`deploy/gcp/build-git.sh`, which the server host uses too), since Lorx's tests need what the server needs (HAL-2156). The second starts only when the first is busy. When a job of hallelx2's has waited 20 seconds, lorx serve starts it. A machine with no runner behind it first gets a one-time registration token in its metadata, and `startup.sh` registers it with that token on boot (HAL-1714), so nobody registers it by hand. The machine powers off after 15 idle minutes. `deploy/gcp/runner/setup-project.sh` grants lorx serve the role for this (look up, start, stop and set metadata, on `lorx-runner-*` only), and `deploy/gcp/runner/create.sh <name>` makes another machine: add it to `RUNNER_POOLS` in `server-config.py`, then deploy.

**Mail.** Lorx sends as `Lorx <hello@lorx.space>` through Spacemail (`mail.spacemail.com:465`, implicit TLS). lorx.space has SPF, DKIM (Spacemail's) and DMARC (`p=none`, reports to `hello@lorx.space`); tighten DMARC to `quarantine` once reports look clean. Measured 2026-09-25: a sign-up code reached the inbox, not spam.

**Deploying.** From a checkout, with gcloud signed in:
1. `deploy/gcp/infra.sh` creates the address, firewall rules, data disk, snapshot schedule and VM, idempotently.
2. `deploy/gcp/deploy.sh --setup` prepares the host, once.
3. `deploy/gcp/deploy.sh --migrate-data` copies the laptop's data, once.
4. `deploy/gcp/deploy.sh` builds the binary in a Debian 13 container, then installs it with the config and units. Run this for every release.
   It also sets each runner pool machine's startup script (`deploy/gcp/runner/startup.sh`) to this checkout's, since a machine otherwise keeps the one it was created with.
5. `deploy/gcp/deploy.sh --release-22`, once, moves the admin sshd off port 22.

Secrets come from `~/.config/lorx` (`mail.env`, `relay.env`) and go straight onto the VM over SSH, never as an argument or a log line. GitHub and Google sign-in secrets live in `~/.config/lorx/lorx.toml` as `[github]` and `[google]` (`client_id`, `client_secret`); `deploy/gcp/server-config.py` copies those sections into the VM's `/etc/lorx/lorx.toml`.

A deploy rewrites `/etc/lorx/lorx.toml` and keeps what the server already runs with. The generated file is staged next to the running one, then merged with it on the VM (`server-config.py --in-place --keep-running`), so the VM's secrets never leave it:

- `[github_app]` (GitHub App CI) always comes from the running config. See [GITHUB_CI.md](GITHUB_CI.md). `/etc/lorx/github-app.pem` is left as it is.
- `[secrets]` (including `master_key_file` and any other keys) always comes from the running config. The key file itself is left as it is.
- `[github]` and `[google]` come from the laptop's `lorx.toml`, or from the running config when the laptop has none, so deploying from any machine leaves sign-in on.
- Any other setting the running config has and the new one lacks stops the deploy, which names it. Add it to `server-config.py`, or remove it from the running config first.

`--release-22` rewrites the config the same way.

Every step can safely run twice and retries, since the connection it was first run over dropped often:
- the config is generated and checked on the laptop, then installed next to the running one and swapped in, so a failing generator installs nothing;
- the running config's settings are merged into that staged file on the VM; a failed merge installs nothing;
- a new Caddyfile is validated with the key before it replaces the running one;
- the health wait is one minute on the VM itself.

Setup also takes these precautions:
- `--release-22` opens port 22 to the internet only when git takes it (until then only IAP reaches it), and a setup run again keeps it for git;
- `--migrate-data` refuses a data directory that is not empty;
- git's tarball is checked against checksums signed by kernel.org's autosigner, whose fingerprint `B8868C80BA62A1FFFAF5FDA9632D3A06589DA6B1` is pinned. HAL-1548 moves the secrets to Secret Manager.

**Going back to an older server.** An older `lorx` refuses to start on a database with migrations it does not know, so undo those first, with the newer binary:

1. Take a disk snapshot and copy the database, then stop `lorx`.
2. As the `lorx` user, run `lorx migrate-down --config /etc/lorx/lorx.toml --keep <the newest migration the older server knows>`. It prints what it undid; what those migrations stored is lost.
3. Install the older binary and start it.

**Verified 2026-09-25** with the account `lorx-probe`, whose credentials are in `~/.config/lorx/probe.env`:
- a 150 MB push over HTTPS (5 min 42 s, the laptop's upload speed);
- an SSH clone of it (4 min 41 s, identical);
- live events arriving 0.3 s after the push, both direct and through the web app;
- a reboot, after which the web app, HTTPS, git over SSH, mail sign-in and the data disk came back by themselves.

## Before: the laptop, behind a relay (HAL-1527, 2026-09-24 to 25)

Retired. The code (`deploy/relay` and `deploy/laptop/lorx-up.sh`) is kept for the record, but the `lorx-relay` Worker and its KV namespace were deleted from the personal Cloudflare account on 2026-11-22, so `lorx-relay.halleluyaholudele.workers.dev` answers 404. Running this mode again means deploying the relay to the mbprep account first. Its limits are why the VM exists.


Lorx has no server of its own yet. `lorx serve` runs on hallelx2's laptop, and a Cloudflare Worker gives it a fixed public address:

```
browser ──> lorx.hallelx2.com (Vercel: the web app)
                │  /api/v1/* proxied, with X-Forwarded-For and the relay key
                ▼
git, bit ──> lorx-relay.halleluyaholudele.workers.dev (Worker, deploy/relay)
                │  forwards to the address in KV "origin"
                ▼
             <random>.trycloudflare.com (quick tunnel) ──> cloudflared ──> lorx serve on 127.0.0.1:4040
```

**Start it:** `deploy/laptop/lorx-up.sh`.
- It builds `lorx` (release), writes `~/.config/lorx/lorx.toml` the first time, and starts `lorx serve`, with data in `~/.local/share/lorx` and logs in `~/.local/state/lorx`.
- It opens a quick tunnel, checks that the tunnel reaches `lorx serve`, and writes the address to the relay's KV as `{ url, published_at }`. It refreshes it every 5 minutes, retries a failed refresh every 30 s (each attempt capped at 60 s), and says in its log when the address has expired. On exit it waits for a refresh already under way before withdrawing the address.
- Every wait fails loudly: the script says "up" only after the relay itself answers.
- If `lorx serve` or the tunnel dies, the script stops. On exit it withdraws the address.
- The relay uses an address only if it was refreshed in the last 15 minutes, is a `*.trycloudflare.com` origin, and is not `api.trycloudflare.com`. A laptop that crashed or slept therefore never leaves the relay pointing at a tunnel name that might later be someone else's.
- A new or withdrawn address takes up to about 40 s to reach every request (the KV edge cache plus the relay's own). While the laptop is down, the relay answers `502 api_unreachable`.

**Addresses.**
- The web app is `https://lorx.hallelx2.com`.
- No git over SSH while Lorx runs here: quick tunnels and the relay carry HTTP only. `ssh.listen` stays unset, and repositories show no SSH clone address. It comes with the server below, on its own port.
- The API and git over HTTPS are `https://lorx-relay.halleluyaholudele.workers.dev`. That is `public_url`, so clone URLs and `bit auth login <host>` use it.

**The client's address** (measured 2026-09-24 with an echo server behind the same path):
- Through the relay and tunnel, the server sees `X-Forwarded-For: <client>, <Cloudflare egress>` from 127.0.0.1. So `auth.proxy_hops = 2`.
- The relay drops every forwarding header it is sent, and sends one address: `CF-Connecting-IP`. The exception is a request carrying the web app's relay key, where it trusts the web app's `X-Forwarded-For`.
- A keyed request without a valid address is refused (`500 relay_misconfigured`) rather than attributed to Vercel's address, so a configuration mistake shows instead of silently rate-limiting every web user together.
- Measured through the relay with a failed sign-in, which records the client address: with the key, the server recorded the forwarded address; without it, a forged `X-Forwarded-For` was ignored and the real address recorded.
- On Vercel, `LORX_TRUSTED_PROXY_HOPS=1` takes the client from Vercel's own header.

**Configuration.**
- **Vercel** (`lorx-site`):
  - `LORX_API_ORIGIN` = the relay address;
  - `LORX_TRUSTED_PROXY_HOPS=1`;
  - `LORX_RELAY_KEY` (sensitive).
- **Worker:** `RELAY_KEY` is a secret, and the KV namespace is bound as `RELAY`.
- The key's only copy on the laptop is `~/.config/lorx/relay.env` (mode 0600). To rotate it:
  1. write a new value to that file;
  2. set it on the Worker with `npx wrangler secret put RELAY_KEY` in `deploy/relay`;
  3. set it on Vercel with `vercel env add LORX_RELAY_KEY production --sensitive --force` (and `preview`), reading the value from the file;
  4. redeploy the site.

**The relay only ever reaches its one origin.** The request path is set on the origin's URL, never resolved against it, because a path like `//example.com/` would otherwise name another host. The first version had exactly this hole: the relay would fetch any site. It was found in review and fixed on 2026-09-24. Request logging on the Worker is off, since logs could hold keys, cookies and git credentials.

**Limits of this setup.**
- It is up only while the laptop is on and online.
- Workers accept request bodies up to 100 MB, so a push larger than that fails. Push in parts, or wait for a server.
- Cloudflare describes quick tunnels as for testing: at most 200 requests in flight, and no server-sent events. Live updates (Step 3) need the real server.
- **Mail** goes out over SMTP through the Hostinger mailbox `founder@hallelx2.com`, which is the catch-all for hallelx2.com. Settings are in `[mail]` / `[mail.smtp]` in `lorx.toml`, and the password is only in that file.
  - Hostinger refuses any other From address than the signed-in one: `553 not owned by user`, measured 2026-09-24. So mail says `Lorx <founder@hallelx2.com>`. Sending as `lorx@` needs a mailbox or alias of its own.
  - At startup the server signs in and logs `SMTP sign-in works`, or says why not.
  - With `provider = "log"`, codes go to `~/.local/state/lorx/lorx.log` instead.
- GitHub sign-in is off until an OAuth app exists (`[github]` in `lorx.toml`). The callback URL is `<web_url>/api/v1/auth/github/callback`. On lorx.space that is `https://lorx.space/api/v1/auth/github/callback`.
- Google sign-in is off until an OAuth client exists (`[google]` in `lorx.toml`). The callback URL is `<web_url>/api/v1/auth/google/callback`. On lorx.space that is `https://lorx.space/api/v1/auth/google/callback`. The site proxies `/api/v1/*` to the API, including both providers' `/start`, `/callback` and `/complete`, and it forwards `Cookie` and every `Set-Cookie`.
- GitHub App CI is off until `[github_app]` is set. See [docs/GITHUB_CI.md](GITHUB_CI.md).
- The quick tunnel's address is random and is kept only in KV. Someone who learned it could reach the server without the relay and choose the address it sees. Acceptable for temporary hosting; a real server with Cloudflare in front closes this.

## Later

When the credits run out, or the load needs it: one small VPS (Hetzner CX22-class, 2 vCPU / 4 GB, SSD) is the cheapest home. The same scripts carry over, with `infra.sh` replaced. Postgres goes on the same box once one machine's SQLite is the limit, and nightly dumps and repository snapshots go to Cloudflare R2.

## Releasing bit (HAL-1585)

The one-line installers (`https://bit.lorx.space/install.sh` and `install.ps1`, served by Cloudflare from `apps/site/public`) download from `https://git.lorx.space/dl/bit`. Caddy serves that path from `/var/lib/lorx-dl` on the VM (see the `handle_path /dl/*` block in `deploy/gcp/Caddyfile`), so the files are public even while the GitHub repository is private.

1. Bump `version` in `crates/bit/Cargo.toml`, merge the change, then tag the merge commit `bit-v<version>` and push the tag.
2. `.github/workflows/release-bit.yml` builds Linux (static musl) and macOS on x86_64 and arm64, and Windows on x64 and arm64. It runs both installers against those archives on Linux, macOS and Windows, then attaches the archives and `SHA256SUMS` to a GitHub release.
3. `deploy/gcp/publish-bit.sh bit-v<version>` downloads that release with `gh` and checks it against `SHA256SUMS`. It then copies the files over IAP, checks them again on the VM, and moves `bit/latest` to the new version. It refuses to overwrite a version that's already published, because anyone who fetched an archive keeps it cached as immutable.

`publish-bit.sh --dir <dir> <version>` publishes archives built elsewhere, provided the directory holds a `SHA256SUMS`. `deploy/build-bit.sh` produces exactly that on your own machine, in Docker, for when Actions can't run (HAL-1595).
- **Linux and macOS** come from `cargo-zigbuild`. Its image carries the macOS SDK, and the arm64 macOS binary is ad-hoc signed, as Apple Silicon requires.
- **Windows (MSVC)** comes from `cargo-xwin`.
- **Checks:** the script runs the Linux build on Alpine and on Debian before writing `SHA256SUMS`.
