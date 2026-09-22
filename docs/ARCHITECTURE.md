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
| `crates/lorx-server` | Git hosting (via `gix`), API, auth, event bus |
| `crates/lorx-actions` | Workflow parser, job DAG planner, scheduler, logs, artifacts, caches, secrets |
| `crates/lorx-runner` | Runner agent: leases jobs, executes them in a sandbox, streams logs |
| `crates/lorx-review` | Review engine: change-request event to inline, structured review comments |
| `apps/web` | The web app |

## Event flow

```
git push ──> lorx-server ──> Event ──┬──> lorx-actions ──> job queue ──> lorx-runner (sandbox)
                                     └──> lorx-review  ──> comments / check status on the change request
```

## Actions engine

- Workflows live in `.lorx/workflows/*.yml`. Accept a large subset of GitHub Actions syntax (`on`, `jobs`, `needs`, `steps`, `run`, matrix, `env`, `secrets`) so existing workflows port with minimal edits.
- `bit run <workflow>` executes the same planner and runner locally, so "works on my machine" and "works in CI" are the same code path.
- Isolation: containers first, Firecracker microVMs for untrusted forks.

## Review engine

- Triggered by `ChangeRequestOpened` / `ChangeRequestUpdated`, and locally by `bit review`.
- Inputs: the diff, the files it touches, repository conventions (`.lorx/review.yml`, `AGENTS.md`), and prior review threads.
- Output: inline comments with severity, plus a check status that branch protection can require.
- Runs as a first-class check, alongside workflows, not a bolt-on bot.
