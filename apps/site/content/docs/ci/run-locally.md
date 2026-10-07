---
title: Run CI on your machine
description: bit run runs your workflows with the same engine Lorx uses, skipping steps that already passed.
---

`bit run` runs your workflows here, with the engine Lorx runs them with, so what passes on your machine is what will pass after you push.

```sh
bit run              # what a push from here would run: jobs whose paths changed
bit run test         # one job, and what it needs first
bit run ci:test      # a job in a particular workflow
bit run --all        # every push job, whatever changed
bit run --list       # the plan, and what would be skipped, without running anything
```

## Steps that already passed are skipped

Every step remembers what it ran with: the files it reads, its command and its settings. If none of that has changed since it last passed, it is skipped instantly. A step that several jobs share runs once.

`bit run --no-cache` runs every step anyway (their results are still remembered).

## Options

| Option | What it does |
|---|---|
| `--all` | Every push job, whatever changed |
| `--no-cache` | Run every step, even ones that passed with the same inputs |
| `--list` | Show the plan without running anything |
| `--json` | Print the plan and results as JSON (step output still goes to stderr) |
| `--file <file>` | One workflow file instead of every one in `.lorx/actions/` |
| `-w, --workflow <name>` | Only this workflow |

Jobs with an `image` run in that container with docker or podman: bit uses `LORX_CONTAINER` if set, otherwise whichever is installed.

## Secrets

A job's `secrets:` come from your environment first, then from `.lorx/secrets.env` in the checkout, one `NAME=value` per line:

```
# .lorx/secrets.env
DEPLOY_TOKEN=tok-...
export API_KEY="with spaces"
```

bit never fetches them from Lorx. It reads the file only if git ignores it, so add `.lorx/secrets.env` to `.gitignore`; a file git would commit is refused, and so is one already tracked. They are masked in the output as `***`, and steps of a job with secrets are never cached. A secret found in neither place fails its job, naming it.

## See the pipeline

```sh
bit ci graph                 # Mermaid: paste into Markdown or mermaid.live
bit ci graph --format dot    # Graphviz
bit ci graph --format json
```

The graph shows every job as a node, `needs` as edges and levels as ranks, and what the step cache would skip.

## Check workflows for mistakes

```sh
bit ci check
```

This prints each problem with its file, line and column, and exits 1 on errors. Run it before you push, or in a git hook.
