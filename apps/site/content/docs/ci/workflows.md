---
title: Workflow files
description: The format of .lorx/actions/*.yml, every key a job takes, and what each does.
---

A workflow is a YAML file in `.lorx/actions/` in your repository, such as `.lorx/actions/ci.yml`. The file's name is the workflow's name. You can have as many workflows as you like, and a job two of them share runs once.

Each top-level key is a job. The shortest job is a name and a command:

```yaml
lint: npm run lint
test: npm test
```

The longer form is a map:

```yaml
test:
  needs: [lint]
  paths: ["src/**", "package.json"]
  steps:
    - npm ci
    - name: unit tests
      run: npm test
  timeout: 20m
```

On a push, Lorx runs the jobs whose `paths` the push touched (every job without `paths`) on the branches they allow. Jobs start in levels: a job waits for everything in its `needs` to pass, and if one fails, the jobs that need it don't run.

## Job keys

| Key | Takes | What it does |
|---|---|---|
| `run` | a command | The job's one step. Use `run` or `steps`, not both. |
| `steps` | a list | Each item is a command, or `name:` plus `run:`. Steps run in order in the same directory, and the job stops at the first that fails. |
| `needs` | job names | Jobs that must pass first. Name a job in another workflow as `workflow:job`. |
| `paths` | globs | Run on a push only when a changed file matches one of them. Globs are relative to the repository root. |
| `branches` | globs | Run on pushes to matching branches only. |
| `matrix` | axes and values | Run the job once per combination: `matrix: { os: [linux, macos], node: [20, 22] }` makes four instances. Each gets its values as environment variables named `MATRIX_<AXIS>`, such as `MATRIX_OS`. |
| `env` | names and values | Environment variables for every step. |
| `image` | an image name | Run the steps in this container image, with docker or podman, instead of on the machine itself. |
| `cache` | directories | For jobs with an `image`: directories kept between runs on the same machine, as container volumes. |
| `runner` | a label | Only a runner with this label takes the job, such as `runner: gpu`. See [Runners](/docs/ci/runners). |
| `timeout` | a duration | `30` or `30m` is minutes, `2h` hours, `90s` seconds, up to a day. The job is stopped when it runs over. |
| `if` | a condition | Run only when it holds. See below. |
| `on` | a schedule | `on: schedule 0 3 * * *` (five cron fields) makes a scheduled job, which never runs on pushes. See the note below. |
| `secrets` | names | Accepted, but not acted on yet: secrets for workflows are coming. |
| `artifacts` | paths | Accepted, but not acted on yet. |

A key Lorx doesn't know is a warning, not an error: the rest of the workflow still runs.

## Conditions

`if` compares what set the run off. It knows two names:
- `branch`: the branch pushed to (empty for a schedule);
- `event`: `push`, `schedule` or `manual`.

Values are quoted, with `'single'` or `"double"` quotes, and comparisons combine with `&&`, `||`, `!` and parentheses:

```yaml
deploy:
  needs: [test]
  if: branch == 'main' && event != 'schedule'
  run: ./deploy.sh
```

## Every step's environment

| Variable | Value |
|---|---|
| `CI`, `LORX` | `true` |
| `LORX_JOB` | The job instance, such as `test (os=linux)` |
| `LORX_WORKFLOW` | The workflow's name |
| `MATRIX_<AXIS>` | Each matrix value |

Your own `env` comes last, and wins.

## Scheduled jobs

A job with `on: schedule …` is left out of push runs. Lorx does not fire schedules yet, so today a scheduled job runs only when you name it: `bit run nightly`.

## Check a workflow

```sh
bit ci check
```

This prints every problem with its line and column, the way compilers do, and shows the plan a push would make. It exits with status 1 when there are errors. See [Run CI on your machine](/docs/ci/run-locally).
