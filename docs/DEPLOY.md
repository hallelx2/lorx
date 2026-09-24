# Deploying Lorx

## Now: the laptop, behind a relay (HAL-1527)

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
- GitHub sign-in is off until an OAuth app exists (`[github]` in `lorx.toml`).
- The quick tunnel's address is random and is kept only in KV. Someone who learned it could reach the server without the relay and choose the address it sees. Acceptable for temporary hosting; a real server with Cloudflare in front closes this.

## Next: a server

When there is a budget, the plan is one small VPS (Hetzner CX22-class, 2 vCPU / 4 GB, SSD) running `lorx serve` under systemd:
- Caddy in front for TLS;
- SQLite to start, then Postgres on the same box;
- nightly database dumps and repository snapshots to Cloudflare R2.

Addresses and the switch:
- `api.lorx.hallelx2.com` goes through Cloudflare's proxy. `git.lorx.hallelx2.com` stays DNS-only, because Cloudflare's proxy caps request bodies at 100 MB on the Free and Pro plans.
- Moving `hallelx2.com`'s DNS to Cloudflare comes first.
- Then point `LORX_API_ORIGIN` at the server and retire the relay.
- git over SSH: set `ssh.listen = "0.0.0.0:2222"` and forward port 22 to it (or set `ssh.public_port = 2222`), DNS-only like `git.`; Cloudflare's proxy does not carry SSH.
