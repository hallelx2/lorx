# Lorx

Lorx is a code forge: git hosting, change requests, an actions engine and a review engine. It runs as a single `lorx serve` process on SQLite or Postgres. Its command line is `bit`.

Every repository is an ordinary git repository, served over smart HTTP and SSH, so any git client works with it unchanged. `bit` is a superset of git: it passes any command it doesn't recognise straight to git (`bit status` runs `git status`), and it adds the commands only a forge can offer, such as change requests, repository creation, importing from GitHub, and running workflows locally.

The hosted instance is at [lorx.space](https://lorx.space).

## Install bit

Linux and macOS:

```sh
curl -fsSL https://lorx.space/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://lorx.space/install.ps1 | iex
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
bit runs list                              # CI runs on Lorx for this repository
bit import github owner/name               # bring a GitHub repository's pull requests across
```

`bit --help` lists everything, and `bit <command> --help` explains a command.

## Run the server

```sh
cargo run --release -p lorx-server --bin lorx -- serve
```

[docs/DEPLOY.md](docs/DEPLOY.md) covers the production setup, and [docs/API.md](docs/API.md) documents the REST API. The API's OpenAPI document lives at `crates/lorx-server/openapi.json`. To run GitHub repositories' CI on Lorx, see [docs/GITHUB_CI.md](docs/GITHUB_CI.md).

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

## Releasing bit

1. Bump `version` in `crates/bit/Cargo.toml`, merge the change, then tag the merge commit `bit-v<version>` and push the tag.
2. `.github/workflows/release-bit.yml` builds every platform and attaches the archives and `SHA256SUMS` to a GitHub release.
3. `deploy/gcp/publish-bit.sh bit-v<version>` copies that release to `https://git.lorx.space/dl/bit` and moves `latest` to it. The installers download from there.

Without GitHub Actions, `deploy/build-bit.sh` builds the same six archives on your own machine in Docker: `cargo-zigbuild` handles Linux and macOS, and `cargo-xwin` handles Windows. Then `deploy/gcp/publish-bit.sh --dir dist/bit-<version> <version>` publishes them.

## Licence

GNU Affero General Public License v3.0 only ([AGPL-3.0-only](LICENSE)).

You may use, change and self-host lorx. If you run a modified version as a network service,
you must offer its users the source of that version.
