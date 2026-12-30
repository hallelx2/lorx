# Lorx

Lorx is a git-compatible code forge: git hosting, change requests, an actions engine and a review engine. It runs as a single `lorx serve` process on SQLite or Postgres. Its command line is `bit`.

Every repository is an ordinary git repository, served over smart HTTP and SSH, so any git client works with it unchanged. `bit` is a superset of git: it passes any command it doesn't recognise straight to git (`bit status` runs `git status`), and it adds the commands only a forge can offer, such as change requests, repository creation, importing from GitHub, and running workflows locally.

The same binary is the open-source server and the managed instance at [lorx.space](https://lorx.space). Self-host it anywhere, or use the hosted control plane, git at `git.lorx.space`, and runners you register yourself. On lorx.space the server can also start managed runner machines when jobs wait.

## Why it is fast

- **One Rust binary.** Git, the API, auth, CI planning and review run in `lorx serve`. There is no separate queue service to operate.
- **The same engine locally and in CI.** `bit run` uses the planner and runner the server uses, and skips steps whose inputs have not changed.
- **Runners you already have.** Any machine with `bit` can take jobs. The hosted instance also starts managed runners when work waits.

## Install bit

Linux and macOS:

```sh
curl -fsSL https://bit.lorx.space/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://bit.lorx.space/install.ps1 | iex
```

From source, in a checkout of this repository (Rust stable):

```sh
cargo install --locked --path crates/bit
```

Each installer downloads the build for your platform (Linux and macOS on x86_64 and arm64, Windows on x64 and arm64), checks it against the release's `SHA256SUMS`, and installs it for your user only; it never needs root or administrator rights. Environment variables change where it goes and what it installs:

| Variable | Default |
|---|---|
| `BIT_INSTALL_DIR` | `~/.local/bin` (Windows: `%LOCALAPPDATA%\Programs\bit`, which gets added to your user PATH) |
| `BIT_VERSION` | the latest release |

bit needs git 2.x.

## Use it

```sh
bit auth login https://git.lorx.space      # approve this device in the browser
bit repo create my-project --push          # from inside a checkout: create it on Lorx and push
bit clone owner/name
bit cr create                              # open a change request for the current branch
bit run                                    # run this checkout's workflows locally
bit runs list                              # CI runs on Lorx for this repository
bit import github owner/name               # bring a GitHub repository's pull requests across
```

`bit --help` lists everything, and `bit <command> --help` explains a command.

### Runners

Register a machine as a runner (Linux and macOS). Mint a one-time token in **Settings → Runners**; it lasts one hour.

```sh
curl -fsSL https://lorx.space/install-runner.sh | sh -s -- --token lorx_rr_… --service
```

`--service` keeps the runner running in the background. Without it, start the runner with `bit runner run`. Details: [docs.lorx.space](https://docs.lorx.space/ci/runners).

### MCP

Agents connect to the hosted Streamable HTTP endpoint with a Lorx Bearer token:

```
https://git.lorx.space/mcp
```

See [docs/mcp.md](docs/mcp.md). A self-hosted server serves `/mcp` on its own host.

## Self-host

```sh
cargo run --release -p lorx-server --bin lorx -- serve
```

[docs/SELF_HOSTING.md](docs/SELF_HOSTING.md) is the quickstart, including Docker Compose. [docs/DEPLOY.md](docs/DEPLOY.md) covers the production setup of lorx.space, and [docs/API.md](docs/API.md) documents the REST API. The API's OpenAPI document lives at `crates/lorx-server/openapi.json`. To run GitHub repositories' CI on Lorx, see [docs/GITHUB_CI.md](docs/GITHUB_CI.md).

## Repository layout

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) is the design record. In short:

| Path | What it is |
|---|---|
| `crates/lorx-server` | `lorx serve`: git hosting, the API, auth, change requests, auto-merge |
| `crates/lorx-db` | Schema, migrations and data access (SeaORM, SQLite and Postgres) |
| `crates/lorx-core` | Types shared by the server and bit |
| `crates/bit` | The command line |
| `crates/lorx-actions`, `crates/lorx-runner` | The workflow engine and its runner |
| `crates/lorx-review` | The review engine |
| `apps/site` | The website and web app (Next.js) |
| `packages/api` | TypeScript types generated from the OpenAPI document |

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Security reports go through [SECURITY.md](SECURITY.md).

## Releasing bit

1. Bump `version` in `crates/bit/Cargo.toml`, merge the change, then tag the merge commit `bit-v<version>` and push the tag.
2. `.github/workflows/release-bit.yml` builds every platform and attaches the archives and `SHA256SUMS` to a GitHub release.
3. `deploy/gcp/publish-bit.sh bit-v<version>` copies that release to `https://git.lorx.space/dl/bit` and moves `latest` to it. The installers download from there.

Without GitHub Actions, `deploy/build-bit.sh` builds the same six archives on your own machine in Docker: `cargo-zigbuild` handles Linux and macOS, and `cargo-xwin` handles Windows. Then `deploy/gcp/publish-bit.sh --dir dist/bit-<version> <version>` publishes them.

## Licence

GNU Affero General Public License v3.0 only ([AGPL-3.0-only](LICENSE)).

You may use, change and self-host Lorx. If you run a modified version as a network service, you must offer its users the source of that version.

Teams that need to modify Lorx and host it privately under different terms can write to [hello@lorx.space](mailto:hello@lorx.space) about a commercial licence.
