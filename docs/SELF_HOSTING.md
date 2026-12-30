# Self-hosting Lorx

Lorx is one open-source Rust binary, `lorx serve`, licensed [AGPL-3.0-only](../LICENSE). You can run that same binary on your own machine. [lorx.space](https://lorx.space) is the managed instance of this repository: hosted control plane, git at `git.lorx.space`, and runner machines the server starts when jobs wait, alongside runners you register yourself.

This page is the self-hosting quickstart. Every setting below is a real `lorx serve` key from [`crates/lorx-server/src/config.rs`](../crates/lorx-server/src/config.rs). Production hosting of lorx.space is a separate operations record: [DEPLOY.md](DEPLOY.md).

## What you run

| Piece | What it is |
|---|---|
| `lorx serve` | Git hosting, the REST API, `/mcp`, auth, change requests, the actions and review engines |
| `bit` | The command line. Talks to whichever host you sign in to |
| Runners | Any machine with `bit` that you register. Jobs wait until a runner takes them |
| `apps/site` | The web app (sign-up, settings, `/device`). Optional for API and git; needed for browser sign-in and `bit auth login` approval |

`lorx serve` starts from built-in defaults, then an optional TOML file (`--config` or `LORX_CONFIG`), then `LORX_*` environment variables (nested keys with `__`, for example `LORX_LOG__FORMAT=json`), then flags. Later sources win.

Defaults:

- listen: `127.0.0.1:4040`
- data: `./data` (`repos/`, `tmp/`, SQLite at `lorx.db`, and `secret.key`)
- mail: `provider = "log"` (sign-up and reset codes go to the server log)
- SSH: off until `ssh.listen` is set
- health: `GET /api/v1/health`

The server needs git 2.45 or later on `PATH` (`git init --ref-format=files`). Rebase merges use `git replay`. Production builds git from source at the version in [`deploy/gcp/GIT_VERSION`](../deploy/gcp/GIT_VERSION).

## From source

```sh
git clone https://github.com/hallelx2/lorx && cd lorx
cargo run --release -p lorx-server --bin lorx -- serve
curl -sS http://127.0.0.1:4040/api/v1/health
```

Flags on `lorx serve`: `--config`, `--data`, `--listen`, `--database-url`.

A minimal config file:

```toml
listen = "0.0.0.0:4040"
data_dir = "/var/lib/lorx"
public_url = "https://git.example.com"
web_url = "https://lorx.example.com"   # defaults to public_url
# database_url = "postgres://lorx@localhost/lorx"   # default: SQLite in data_dir

[log]
format = "json"

[auth]
proxy_hops = 1          # number of reverse proxies in front of Lorx
signup_open = true

[ssh]
listen = "0.0.0.0:2222"
# public_host = "git.example.com"
# public_port = 22      # when 22 is forwarded to 2222
```

The same settings as environment variables:

| Variable | Config key |
|---|---|
| `LORX_LISTEN` | `listen` |
| `LORX_DATA_DIR` | `data_dir` |
| `LORX_DATABASE_URL` | `database_url` |
| `LORX_PUBLIC_URL` | `public_url` |
| `LORX_WEB_URL` | `web_url` |
| `LORX_SECRET_KEY` | `secret_key` (32+ bytes, hex; otherwise generated into `<data_dir>/secret.key`) |
| `LORX_LOG__FORMAT` | `log.format` (`pretty` or `json`) |
| `LORX_LOG__FILTER` | `log.filter` |
| `LORX_AUTH__PROXY_HOPS` | `auth.proxy_hops` |
| `LORX_AUTH__SIGNUP_OPEN` | `auth.signup_open` |
| `LORX_SSH__LISTEN` | `ssh.listen` |
| `LORX_MAIL__PROVIDER` | `mail.provider` (`log`, `smtp`, `resend`) |
| `LORX_MAIL__FROM` | `mail.from` |
| `LORX_SECRETS__MASTER_KEY_FILE` | `secrets.master_key_file` |

GitHub sign-in is off until `[github]` is set (`client_id`, `client_secret`). The OAuth callback URL is `<web_url>/api/v1/auth/github/callback` (the same origin the browser used to start, so the `__Host-` cookie is sent). On lorx.space that URL is `https://lorx.space/api/v1/auth/github/callback`.

Google sign-in is off until `[google]` is set (`client_id`, `client_secret`). The OAuth callback URL is `<web_url>/api/v1/auth/google/callback` (the same origin the browser used to start, so the `__Host-` cookie is sent). Create a Web application client in Google Cloud and add that URL as an authorized redirect URI. On lorx.space that URL is `https://lorx.space/api/v1/auth/google/callback`.

Put TLS in front of the server. `bit` sends tokens over plain HTTP only to localhost, unless `LORX_INSECURE_HTTP=1`.

## Docker Compose

The repository root has a [`Dockerfile`](../Dockerfile) and [`docker-compose.yml`](../docker-compose.yml). The image builds `lorx serve` from the checkout and runs it as user `lorx` with data on a volume.

```sh
docker compose up --build
curl -sS http://127.0.0.1:4040/api/v1/health
```

The compose file sets:

- `LORX_LISTEN=0.0.0.0:4040` (the default bind is loopback, which a container cannot publish)
- `LORX_DATA_DIR=/var/lib/lorx`
- `LORX_PUBLIC_URL=http://localhost:4040`

Change `LORX_PUBLIC_URL` to the URL people will use before you put the instance on a network. For Postgres, set `LORX_DATABASE_URL=postgres://…` and run Postgres yourself; the default remains SQLite in the data volume.

## First account

With the default mail provider, start a sign-up and read the 6-digit code from the server log (`mail (log only, no provider configured)`).

The browser UI lives in `apps/site`:

```sh
cd apps/site
bun install
LORX_API_ORIGIN=http://127.0.0.1:4040 bun run dev    # http://localhost:4042
```

Set `web_url` (or `LORX_WEB_URL`) to that origin so links in mail and `bit auth login` open the right `/device` page. `bit auth login http://localhost:4040` talks to the API; approval happens in the web app.

Until you configure mail, keep `auth.signup_open` in mind: anyone who can reach the server can start a sign-up, and the codes are in the log.

## Point bit at your instance

```sh
bit auth login http://localhost:4040
bit repo create my-project --push
```

`LORX_HOST` sets the default host. Git over HTTPS uses `https://<host>/<owner>/<repo>.git`. SSH clone URLs appear only when `ssh.listen` is set.

## Runners

CI jobs wait until a runner takes them. Register a machine against your instance (Linux and macOS):

```sh
# After you mint a token in Settings → Runners (browser session, step-up).
# The installer defaults to https://git.lorx.space; pass --server for a self-hosted host.
curl -fsSL https://lorx.space/install-runner.sh | sh -s -- --token lorx_rr_… --server https://git.example.com --service
```

With `bit` already installed:

```sh
bit runner install --token lorx_rr_… --server https://git.example.com --service
bit runner status
```

A registration token lasts one hour and works once. `lorx.space` can also start managed runner machines when jobs wait (`runner_pools` in the server config, Google Compute Engine). A self-hosted server leaves `runner_pools` empty unless you configure pools of your own.

Keep runners to code you trust: a job runs as the user running `bit runner run`.

## MCP

A self-hosted server serves the same Streamable HTTP endpoint:

```
POST https://git.example.com/mcp
Authorization: Bearer lorx_pat_…
```

See [mcp.md](mcp.md). On lorx.space the URL is `https://git.lorx.space/mcp`.

## Managed lorx.space and self-hosting

| | Self-hosted | lorx.space |
|---|---|---|
| Software | This repository, AGPL-3.0-only | The same `lorx serve` binary |
| Where it runs | Your machine, VM, or Compose | Managed control plane |
| Git / API | Your `public_url` | `https://git.lorx.space` |
| Web app | `apps/site` you run | `https://lorx.space` |
| Runners | Machines you register | Your runners, plus managed pools the server starts when jobs wait |
| GitHub sign-in | Your OAuth app in `[github]` | Configured on the hosted instance |
| Google sign-in | Your OAuth client in `[google]` | Configured on the hosted instance |
| Mail | Log, SMTP, or Resend | Hosted mail |

If you modify Lorx and run it as a network service, AGPL-3.0 requires you to offer users the source of that version. Teams that need different terms can write to [hello@lorx.space](mailto:hello@lorx.space).
