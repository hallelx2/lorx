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
- It opens a quick tunnel and writes the tunnel's address to the relay's KV.
- Ctrl-C stops everything and clears the address. The relay then answers `502 api_unreachable` at once, rather than timing out.

**Addresses.**
- The web app is `https://lorx.hallelx2.com`.
- The API and git over HTTPS are `https://lorx-relay.halleluyaholudele.workers.dev`. That is `public_url`, so clone URLs and `bit auth login <host>` use it.

**The client's address** (measured 2026-09-24 with an echo server behind the same path):
- Through the relay and tunnel, the server sees `X-Forwarded-For: <client>, <Cloudflare egress>` from 127.0.0.1. So `auth.proxy_hops = 2`.
- The relay drops every forwarding header it is sent, and sends one address: `CF-Connecting-IP`. The exception is a request carrying the web app's relay key, where it trusts the web app's `X-Forwarded-For`.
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
  3. set it on Vercel with `vercel env add LORX_RELAY_KEY production --sensitive --force`, reading the value from the file;
  4. redeploy the site.

**Limits of this setup.**
- It is up only while the laptop is on and online.
- Workers accept request bodies up to 100 MB, so a push larger than that fails. Push in parts, or wait for a server.
- Mail goes to `~/.local/state/lorx/lorx.log` until a provider is configured (`[mail]` in `lorx.toml`). New accounts read their sign-up code there.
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
