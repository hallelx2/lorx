# Security

Lorx hosts git repositories, issues credentials, runs CI on machines you register, and serves an MCP endpoint. A bug in those paths can leak a private repository, mint lasting access, or run untrusted code on a runner.

## Reporting

Report a vulnerability privately, through one of the channels below.

- GitHub: **Report a vulnerability** on the [Security tab](https://github.com/hallelx2/lorx/security/advisories/new)
- Email: [hello@lorx.space](mailto:hello@lorx.space)

Include the affected version or commit, the host (`lorx.space` or a self-hosted instance), steps to reproduce, and the impact. Expect a first reply within 72 hours.

Please give us time to ship a fix before you publish. We will credit reporters who want to be named.

## Supported versions

| Version | Supported |
|---|---|
| `main` | Yes |
| Latest `bit` release (`bit-v*` tags) | Yes |
| Older `bit` releases | Best effort; upgrade with `bit upgrade` |

The hosted instance at [lorx.space](https://lorx.space) tracks `main`. Self-hosted operators should run a current `lorx serve` build and keep git at 2.45 or later.

## Scope

These are in scope:

- **Runner registration tokens** (`lorx_rr_…`). A token is one-time, lasts one hour, and is minted only from a signed-in browser session after step-up. A personal access token cannot mint one. The runner then holds its own `lorx_rc_` credential.
- **Bearer tokens and sessions.** Personal access tokens (`lorx_pat_…`), device access tokens, and browser sessions. Tokens are stored as hashes. Risky actions (creating a token, adding a push key, managing runners) need step-up. Cookie-authenticated writes need a matching `x-csrf-token`.
- **`POST /mcp`.** The Streamable HTTP MCP endpoint uses the same Bearer tokens, sessions, repository visibility and token scopes as the REST API. Unauthenticated requests return `401`.
- **GitHub sign-in.** The OAuth callback is bound to a one-time `state`, PKCE, and a browser nonce. A replayed or forged callback is refused.
- **Git push and pull.** Smart HTTP (`/{owner}/{repo}.git`) accepts an access token as the HTTP Basic password or as a Bearer token. Browser cookies are ignored on git routes. SSH uses a registered key when `ssh.listen` is set. A private repository the caller cannot see is reported as not found.
- Auth bypass, privilege escalation, secret disclosure (`secret.key`, `secrets.master_key_file`, mail credentials), and runner isolation failures (a runner leasing another account's jobs, or a job token reading a repository it was not given).

These are out of scope:

- Reports against a self-hosted instance you do not operate, without the operator's permission
- Denial of service that needs more traffic than a single client is already rate-limited for, unless it is a cheap amplification
- Findings that require a stolen password, token or runner credential that the reporter already holds
- Social engineering of Lorx maintainers or users
- Missing security headers on the marketing site with no demonstrated impact

## Self-hosted operators

- Put TLS in front of `lorx serve`. `bit` refuses to send tokens over plain HTTP except to localhost.
- Set `public_url` to the URL people reach, and `auth.proxy_hops` to the number of reverse proxies you run. The default `0` ignores `X-Forwarded-For`.
- Keep `<data_dir>/secret.key` and any `secrets.master_key_file` readable only by the server user.
- Runners execute repository code as the user that runs `bit runner run`. Keep them on machines that hold nothing else you care about, and only for repositories whose code you trust.
- Default mail writes sign-up codes to the server log. Configure SMTP or Resend before opening sign-up on a public host.

See [docs/SELF_HOSTING.md](docs/SELF_HOSTING.md) and [docs/mcp.md](docs/mcp.md).
