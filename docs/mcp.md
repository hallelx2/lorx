# MCP

Lorx serves a [Model Context Protocol](https://modelcontextprotocol.io) endpoint at `/mcp` on the same host as the API and git. Agents and MCP clients (Cursor, Claude, Grok, and others) connect with a Lorx Bearer token and inspect or act on repositories, change requests, CI runs and runners.

The public API hosts are `https://git.lorx.space` and `https://api.lorx.space`. `https://lorx.space` is the web app and does not serve `/mcp`.

The transport is Streamable HTTP: JSON-RPC 2.0 over `POST /mcp`. `GET` and `DELETE` return `405`. The server speaks protocol versions `2025-03-26` and `2024-11-05` over that POST transport, and accepts JSON-RPC batches. After `initialize`, send `MCP-Protocol-Version` with the negotiated version. An unsupported value returns `400`. Responses include the same header.

List tools page with `limit`. `list_runs` returns `next_before`, `list_repositories` returns `next_after`, and `list_pull_requests` returns `next_offset`. Pass those values back as `before`, `after` or `offset`.

## Authentication

Send a personal access token or a device access token:

```http
POST /mcp
Authorization: Bearer lorx_pat_…
Content-Type: application/json
```

Unauthenticated requests return `401` with `WWW-Authenticate: Bearer realm="lorx"`.

Every tool call uses the same repository visibility and token scopes as the REST API. A private repository the caller cannot see is reported as not found. A token with `runs: read` can list and read runs; starting, cancelling or rerunning a run needs `runs: write`.

Runner listing and registration tokens follow the REST runner endpoints: they need a signed-in browser session (and step-up to mint a token). A personal access token cannot manage runners. To mint a repository registration token, pass `owner` and `repo`, or `repository` as `owner/name`. Omit those fields only when you want an account-scoped token.

## Tools

| Tool | What it does |
|---|---|
| `list_repositories` | Repositories the caller can see; optional `owner` |
| `get_repository` | One `owner/name` repository |
| `list_runs` | CI runs; filter by `status`, `branch`, `limit` |
| `get_run` | A run with jobs and steps |
| `get_run_logs` | Job logs, tailed and capped so a huge log cannot fill the context |
| `trigger_run` | Start workflows on a ref |
| `cancel_run` | Cancel a queued or running run |
| `rerun_run` | Rerun a finished run (`failed_only` optional) |
| `list_runners` | Registered runners, labels, online/offline |
| `create_runner_token` | One-hour runner registration token |
| `list_pull_requests` | Change requests on a repository |
| `get_pull_request` | One change request |

Issues are not exposed: Lorx Projects is not built yet, and this endpoint adds no tables.

## Cursor

In Cursor MCP settings, add a remote server:

```json
{
  "mcpServers": {
    "lorx": {
      "url": "https://git.lorx.space/mcp",
      "headers": {
        "Authorization": "Bearer lorx_pat_…"
      }
    }
  }
}
```

On a self-hosted instance, use that host's `/mcp` URL.

## Claude

In Claude, add a custom connector whose URL is `https://git.lorx.space/mcp`. Under request headers, send `Authorization` as `Bearer lorx_pat_…`.

Claude Desktop's `claude_desktop_config.json` launches local servers with `command`. For a remote Lorx endpoint, use a stdio bridge such as `mcp-remote` (needs Node.js):

```json
{
  "mcpServers": {
    "lorx": {
      "command": "npx",
      "args": [
        "-y",
        "mcp-remote",
        "https://git.lorx.space/mcp",
        "--header",
        "Authorization:${LORX_AUTH}"
      ],
      "env": {
        "LORX_AUTH": "Bearer lorx_pat_…"
      }
    }
  }
}
```

Give the token only the repository scope and permissions the agent needs, and a short expiry. See [Access tokens](https://lorx.space/docs/account/tokens).
