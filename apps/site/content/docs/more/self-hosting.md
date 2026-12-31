---
title: Self-hosting
description: Run the same lorx serve binary yourself, with SQLite or Postgres, and register your own runners.
---

Lorx is one open-source Rust binary, `lorx serve`, licensed AGPL-3.0-only. You can run that same binary on your own machine. [lorx.space](https://lorx.space) is the managed instance of this repository.

Every setting below is a real `lorx serve` key from `crates/lorx-server/src/config.rs`.

## What you run

| Piece | What it is |
|---|---|
| `lorx serve` | Git hosting, the REST API, `/mcp`, auth, change requests, the actions and review engines |
| `bit` | The command line. Talks to whichever host you sign in to |
| Runners | Any machine with `bit` that you register. Jobs wait until a runner takes them |
| `apps/site` | The web app. Optional for API and git; needed for browser sign-in and `bit auth login` approval |

`lorx serve` starts from built-in defaults, then an optional TOML file (`--config` or `LORX_CONFIG`), then `LORX_*` environment variables, then flags.

Defaults:

- listen: `127.0.0.1:4040`
- data: `./data` (`repos/`, `tmp/`, SQLite at `lorx.db`, and `secret.key`)
- mail: `provider = "log"`
- SSH: off until `ssh.listen` is set
- health: `GET /api/v1/health`

The server needs git 2.45 or later on `PATH`.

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
web_url = "https://lorx.example.com"

[auth]
proxy_hops = 1
signup_open = true

[ssh]
listen = "0.0.0.0:2222"
```

GitHub sign-in is off until `[github]` is set (`client_id`, `client_secret`). The GitHub callback URL is `<web_url>/api/v1/auth/github/callback`. Google sign-in is off until `[google]` is set (`client_id`, `client_secret`). The Google callback URL is `<web_url>/api/v1/auth/google/callback`.

## Docker Compose

The repository root has a `Dockerfile` and `docker-compose.yml`.

```sh
docker compose up --build
curl -sS http://127.0.0.1:4040/api/v1/health
```

## Point bit at your instance

```sh
bit auth login http://localhost:4040
bit repo create my-project --push
```

## Runners

```sh
curl -fsSL https://lorx.space/install-runner.sh | sh -s -- --token lorx_rr_… --server https://git.example.com --service
```

A registration token lasts one hour and works once. See [Runners](/docs/ci/runners).

## MCP

A self-hosted server serves the same Streamable HTTP endpoint:

```
POST https://git.example.com/mcp
Authorization: Bearer lorx_pat_…
```

On lorx.space the URL is `https://git.lorx.space/mcp`.
