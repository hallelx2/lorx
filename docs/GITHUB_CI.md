# Run GitHub CI on Lorx

Lorx can run a linked GitHub repository's CI and report the result as a native GitHub Check Run (`Lorx / <workflow>`). The feature is off until a GitHub App is configured, so existing deployments are unchanged.

## 1. Register a GitHub App

1. Open [GitHub Apps](https://github.com/settings/apps) (or your organisation's Developer settings) and create an app.
2. Homepage URL: your Lorx web URL.
3. Webhook URL: `<public_url>/api/v1/github/app/webhook`.
4. Webhook secret: a long random string. Keep it for `webhook_secret` below.
5. Permissions:
   - Contents: Read
   - Checks: Read and write
   - Commit statuses: Read
   - Deployments: Read
   - Metadata: Read
   - Pull requests: Read and write
6. Subscribe to events: **Push**, **Pull request**, **Status**, **Deployment** and **Deployment status**. **Checks: Read and write** already delivers `check_run` and `check_suite` (including **Re-run**); GitHub Apps with that permission are subscribed automatically. If Re-run on a Lorx check does nothing after this server is deployed, open the App → **Permissions & events** → **Subscribe to events**, tick **Check run** and **Check suite**, save, and accept the update on the installation if GitHub asks. Existing installations must approve **Commit statuses: Read**, **Deployments: Read** and **Pull requests: Read and write** (and the new events) before Lorx can comment on pull requests and show Cloudflare, Vercel and other Apps' results. Until then Lorx still runs its own CI; missing permission is logged and those external results stay empty.
7. Under **Post installation**, set Setup URL to `<web_url>/api/v1/github/connect/callback` and tick **Redirect on update**. This brings people back to Lorx after they install. Leave "Request user authorization (OAuth) during installation" off: it disables the Setup URL.
8. Generate a private key and download the PEM file.
9. Note the App ID.

`installation` and `installation_repositories` events reach every GitHub App; there is nothing to subscribe to.

## 2. Configure Lorx

In `lorx.toml`:

```toml
[github_app]
app_id = "123456"
private_key_file = "/etc/lorx/github-app.pem"
webhook_secret = "…"
# Optional; defaults are GitHub.com.
# api_base = "https://api.github.com"
# git_base = "https://github.com"
```

Or with the environment (`LORX_GITHUB_APP__APP_ID`, `LORX_GITHUB_APP__PRIVATE_KEY` or `LORX_GITHUB_APP__PRIVATE_KEY_FILE`, `LORX_GITHUB_APP__WEBHOOK_SECRET`). Restart `lorx serve`. The log line `GitHub App CI is on` means the App loaded. With no `[github_app]` section the server starts as before.

Keep the PEM readable only by the server user.

### Production VM (`deploy/gcp/deploy.sh`)

`deploy.sh` rewrites `/etc/lorx/lorx.toml` from `server-config.py` on every deploy. The generator writes the VM settings and carries GitHub and Google sign-in from the laptop. GitHub App CI stays in the VM's own config.

To turn App CI on:

1. Put the App PEM at `/etc/lorx/github-app.pem`, owned `root:lorx`, mode `0640`. Deploy leaves this file as it is.
2. Append the `[github_app]` table to `/etc/lorx/lorx.toml` (`app_id`, `private_key_file = "/etc/lorx/github-app.pem"`, `webhook_secret`). Keep the webhook secret on the VM: out of the repository, out of `~/.config/lorx`, and out of deploy logs.
3. Restart `lorx serve`. Confirm the journal has `GitHub App CI is on`.

The next `deploy/gcp/deploy.sh` (and `deploy.sh --release-22`) copies that table from the running config into the rewritten file on the VM, with `server-config.py --in-place --keep-running`. The webhook secret stays on the VM. A VM whose config has no `[github_app]` gets the generated file as written, so App CI stays off. If the running table is incomplete, or the merge cannot run, the deploy stops and leaves the running config in place.

## 3. Connect a repository

In Lorx, open **Integrations** and press **Connect GitHub**:

1. Link your GitHub account, if it isn't linked yet. Lorx uses it to check what you administer.
2. Choose repositories on GitHub. It brings you back to Lorx.
3. Press **Run on Lorx** beside a repository. That creates a Lorx repository with the same visibility as the GitHub repository, or uses one you already have, and links it. A public GitHub repository's runs are visible to signed-out visitors. A private one stays 404.

Only repositories you administer on GitHub are listed, and linking checks again. The `installation_id` GitHub sends back can be forged, so Lorx never takes it as proof: it asks GitHub for your permission on the installation's repositories, by your numeric account id. The return is also bound to the browser session that started it, once, for an hour. In an organisation with more than 300 repositories in the installation, the return looks at the first 300 for one you administer; past that, link by hand. When that takes longer than 15 seconds, Lorx sends you on and finishes the check in the background.

If the app is removed, suspended, or loses the repository on GitHub, pushes and pull requests stop starting runs and the link shows **no access**. (Running an earlier run again still works: Lorx has its code.) They resume when a suspension ends or the repository is allowed again. An app that was removed and installed again is a new installation: press **Reconnect** once.

### By hand

The Lorx repository owner links it from a browser session. Tokens cannot administer a repository, and an `Authorization` header makes the server ignore session cookies. The owner must have a linked GitHub account that is an admin of the GitHub repository. The GitHub App must already be installed on that repository, and `installation_id` must match that installation.

```sh
# After signing in, keep the session cookies in cookies.txt.
CSRF=$(curl -s -c cookies.txt -b cookies.txt "$LORX/api/v1/auth/csrf" | jq -r .token)
curl -X PUT "$LORX/api/v1/repos/you/app/github" \
  -b cookies.txt \
  -H "x-csrf-token: $CSRF" \
  -H "Content-Type: application/json" \
  -d '{"owner":"acme","name":"app","installation_id":12345678}'
```

Inspect with `GET /api/v1/repos/you/app/github`. Unlink with `DELETE`. Set `"enabled": false` to keep the link and ignore webhooks.

The GitHub repository should contain Lorx workflows in `.lorx/actions/` (or `.lorx/ci.yml`).

## What happens on a push or pull request

1. GitHub delivers `push` or `pull_request` (`opened`, `synchronize`, `reopened`, `closed`) to the webhook.
2. Lorx verifies `X-Hub-Signature-256` and ignores a repeated `X-GitHub-Delivery`.
3. Lorx obtains an installation token, fetches the commit into the linked Lorx repository, and starts the usual CI pipeline. A delivery that fails is retried with backoff over minutes. If Lorx still cannot start, it posts a failed check saying so, stores the reason without secrets, and shows the delivery on the repository's GitHub settings with a retry.
4. A newer commit on the same branch, or on the same pull request, cancels that workflow's older queued and running runs. The commit GitHub has now is what counts, not which webhook arrived last, so a late or repeated delivery never cancels the newest commit's run. Runs on another branch, another workflow, another repository, or a fork's pull request of the same branch name are left alone. The default branch is treated like any other. A workflow can keep its older runs with `cancel_in_progress: false` (for a deploy, say). Closing a pull request cancels its remaining runs. The older Check Run ends as cancelled and names the run that replaced it, or says the pull request was closed.
5. Lorx creates or updates a Check Run on that commit, with `details_url` pointing at the Lorx run page.
6. When the run does not pass, the Check Run's summary names each failed job and its step (the first 10), or the workflow file, line and message when the workflow is not valid.
7. On a pull request, once every Lorx run for the latest head has finished, Lorx keeps **one** status comment and edits that same comment on later pushes, reruns and recoveries. The comment names the commit, pass and fail counts, each failed job and step with its exit code and a log link, duration (and the comparison with `main` when a passed run of that workflow exists there), review findings when the change has them, and a preview link when a job reports one. A pull request that passes with no preview and no findings gets no comment. If an earlier failure already posted a comment and a later push passes, that same comment is updated. The comment never includes job logs, secret values, or error text. If the App still has **Pull requests: Read** only, GitHub answers 403: Lorx logs a warning and the Check Run still finishes. Existing installations must approve **Pull requests: Read and write**.
8. **Re-run** on one Lorx check sends `check_run` `rerequested` and runs that Lorx run again. **Re-run all checks** sends `check_suite` `rerequested` and runs every Lorx run on the commit again. The check goes back to queued, then shows the new result. A repeated delivery starts one re-run. A disabled link, a removed or suspended installation, and a fork's pull request keep the same rules as a push, including no secrets for forks.
9. Lorx also reads check runs, commit statuses and deployments that other GitHub Apps (Cloudflare, Vercel, and any other) report on the same commit, and shows them on the commit, run and change request pages. Lorx's own `Lorx / <workflow>` checks are not imported back. Linear issue keys (`HAL-1234`) in a change request's title, body or branch, or in a GitHub pull request's title, body or branch, are shown as links. A private repository stays 404 to anyone who cannot see it, including these checks.

## API

| Method | Path | |
|---|---|---|
| PUT | `/api/v1/repos/{owner}/{repo}/github` | Link or replace `{ owner, name, installation_id, enabled? }` |
| GET | `/api/v1/repos/{owner}/{repo}/github` | The current link |
| GET | `/api/v1/repos/{owner}/{repo}/commits/{sha}/checks` | External GitHub checks and deployments of that commit |
| GET | `/api/v1/repos/{owner}/{repo}/github/deliveries` | Pushes Lorx gave up on |
| POST | `/api/v1/repos/{owner}/{repo}/github/deliveries/{id}/retry` | Try one of those again |
| DELETE | `/api/v1/repos/{owner}/{repo}/github` | Unlink |
| GET | `/api/v1/github/connect/start` | Sends the browser to GitHub to install the App |
| GET | `/api/v1/github/connect/callback` | The App's Setup URL |
| GET | `/api/v1/github/installations` | Installations you showed you can reach |
| GET | `/api/v1/github/installations/{id}/repos?page=` | The repositories there that you administer |
| POST | `/api/v1/github/repos` | Run one on Lorx: `{ installation_id, owner, name, into? }` |
| POST | `/api/v1/github/app/webhook` | GitHub App webhook (HMAC, not a Lorx session) |
