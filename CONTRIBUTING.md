# Contributing

Lorx is a git-compatible code forge: git hosting, change requests, an actions engine, a review engine, and the `bit` command line. The design record is [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Product work is tracked in Linear under the [Lorx initiative](https://linear.app/hallelx2/initiative/lorx-aaaba72415c6); [CLAUDE.md](CLAUDE.md) lists the projects and the build order.

The best contribution is a check that comes from something that actually happened: a command that failed, a push that was accepted when it should have been refused, a runner that dropped a job. That report already contains the test case.

## Setup

You need:

- Rust stable (`edition = "2024"` in the workspace)
- git 2.45 or later (`lorx serve` creates repositories with `git init --ref-format=files`; merge with rebase uses `git replay`)
- For the web app: [Bun](https://bun.sh)

```sh
git clone https://github.com/hallelx2/lorx && cd lorx
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Lorx's own CI is `.lorx/actions/ci.yml`. It runs the same fmt, clippy and test commands, plus OpenAPI drift, Postgres tests, the TypeScript client, and the site build. `cargo nextest run --workspace` is what that CI uses for tests; `cargo test --workspace` is enough for a local check.

The server, from a checkout:

```sh
cargo run --release -p lorx-server --bin lorx -- serve
```

By default it listens on `127.0.0.1:4040` and keeps data in `./data`. [docs/SELF_HOSTING.md](docs/SELF_HOSTING.md) covers a longer-running instance.

The web app, in another terminal:

```sh
cd apps/site
bun install
LORX_API_ORIGIN=http://127.0.0.1:4040 bun run dev    # http://localhost:4042
```

`bit` from source:

```sh
cargo install --locked --path crates/bit
```

## What to change

Match the crate that owns the behaviour:

| Path | What it is |
|---|---|
| `crates/lorx-server` | `lorx serve`: git hosting, the API, auth, change requests |
| `crates/lorx-db` | Schema, migrations and data access |
| `crates/lorx-core` | Types shared by the server and `bit` |
| `crates/bit` | The command line |
| `crates/lorx-actions`, `crates/lorx-runner` | The workflow engine and its runner |
| `crates/lorx-review` | The review engine |
| `apps/site` | The website and web app |

Document only flags, endpoints and config keys that exist. A command belongs in `bit --help`, a route in `crates/lorx-server/openapi.json` or the server router, and a setting in `crates/lorx-server/src/config.rs`.

When you change a handler, keep `crates/lorx-server/openapi.json` in step (`UPDATE_OPENAPI=1 cargo test -p lorx-server --test openapi`) and regenerate the TypeScript types (`cd packages/api && bun run generate`). CI fails when either drifts.

## Commits

Use [Conventional Commits](https://www.conventionalcommits.org/):

```
feat(bit): add bit runs watch
fix(server): refuse a runner registration token after it expires
docs(oss): describe self-hosting from the server config
chore(github): add issue and pull request templates
```

The subject is imperative, lower case after the type, and names the crate or area in the scope. One change per pull request.

## Pull requests

Open the pull request against `main`. The body uses the template in [.github/PULL_REQUEST_TEMPLATE.md](.github/PULL_REQUEST_TEMPLATE.md):

- `## Summary` — what changed and why
- `## Proof` — the commands you ran and their output, or a recording
- `## Invariant review` — the behaviours this change must not break, and how you checked them

A proof can be test output in a fenced block. For a bug fix, include the failing case and the passing case. For a docs change, list every command, endpoint and config key you mentioned and where you verified it.

Keep secrets, tokens and private repository names out of issues, pull requests and logs.

## Licence

Lorx is licensed under the GNU Affero General Public License v3.0 only ([AGPL-3.0-only](LICENSE)). By contributing, you agree that your contribution is licensed under the same terms.

You may use, change and self-host Lorx. If you run a modified version as a network service, you must offer its users the source of that version.
