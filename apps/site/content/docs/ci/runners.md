---
title: Runners
description: Make any machine with bit a runner for your account or one repository, route jobs to it with labels, and drain or remove it.
---

A runner is a machine that takes CI jobs from Lorx and runs them. It uses the same engine as `bit run`. Any computer with bit can be one: your laptop, a server, a machine with a GPU.

## Register a runner in one step

1. Open **Settings → Runners** (for your account), or a repository's **Settings → Runners** (for that repository only), and choose **Register a runner**. It asks for your password, then shows a one-time token that works for an hour.
2. On the machine, run the installer with that token. It installs `bit` if needed, registers the machine, and can keep the runner running in the background:

```sh
curl -fsSL https://lorx.space/install-runner.sh | sh -s -- --token lorx_rr_…
```

To start it as a user-level service (systemd on Linux, launchd on macOS) that restarts on failure:

```sh
curl -fsSL https://lorx.space/install-runner.sh | sh -s -- --token lorx_rr_… --service
```

Optional flags: `--server https://git.lorx.space`, `--name ci-1`, `--labels gpu,ssd`.

The token is traded for the runner's own credential, kept in a file only you can read. If you did not pass `--service`, start it with `bit runner run`. It then takes jobs until you stop it:
- Ctrl-C once finishes the job in hand and stops;
- twice stops at once, and the job goes back in the queue.

Check it with `bit runner status`. Remove the local registration and the service with `bit runner unregister`. If `--service` fails after the machine is registered, the registration is kept: start it with `bit runner run`, or retry with `bit runner install --service` (no new token).

## Register with bit already installed

```sh
bit runner install --token lorx_rr_…
bit runner run
```

Or register and start the background service in one command:

```sh
bit runner install --token lorx_rr_… --service
```

The older two-step form still works: `bit runner register --token lorx_rr_…`, then `bit runner run`.

| Option | What it does |
|---|---|
| `--name <name>` | What to call it (the machine's name by default) |
| `--labels a,b` | Extra labels it offers. Its operating system, architecture, CPU count, memory and Docker are always added, such as `linux`, `x64`, `cpu-8`, `mem-16g` and `docker`. |
| `--server <url>` | The Lorx host (`bit runner install`) |
| `--service` | Install and start a user-level background service. After a successful registration, `bit runner install --service` can add or retry the service without a new token. |
| `bit runner run --once` | Run one job, then stop |
| `bit runner run --idle-exit 15m` | Stop after that long with no job |
| `bit runner unregister` | Stop the service if it is installed, and remove the local registration |

On Linux the service is a systemd user unit (`lorx-runner.service`). To keep it running after you log out: `loginctl enable-linger "$USER"`. On macOS it is a launchd agent (`space.lorx.runner`).

## Which jobs a runner takes

- A runner registered on your account takes jobs from every repository you own. One registered on a repository takes only that repository's jobs. A runner never sees another account's jobs.
- A job with `runner: gpu` goes only to a runner with the label `gpu`. A job with no `runner` goes to any of your runners.

The Runners page shows each runner's state (idle, busy, draining or offline), and the routing its labels make.

## Drain or remove a runner

- **Drain** lets it finish its job and take no more. **Resume** undoes it.
- **Remove** stops its credential working at once, and a job it was running goes back in the queue for another runner.
- On the machine, `bit runner unregister` stops the background service and deletes the local credential. Remove the runner in Settings as well if it should disappear from the list. Registering again with a new token replaces the local credential; the previous runner stays on the server until you remove it in Settings.

## Keep runners to code you trust

A job runs as the user running `bit runner run`, and can read what that user can. Run runners under a dedicated user, on machines that hold nothing else you care about, and keep them to repositories whose code you trust.
