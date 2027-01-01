# apps/site

The Lorx web frontend (lorx.space): the public site and the signed-in app.

| Surface | Code | Styles |
|---|---|---|
| Public site, `src/app/(marketing)`: `/`, `/product`, `/pricing`, `/about`, `/docs`, `/sign-in`, `/sign-up` and the rest | `src/module/public`, `src/module/docs`, `src/module/site` | `public/css/design/*`, `lorx.css` |
| App, `src/app/(app)` | `src/module/{app,actions,code,cr,review}` | `dash.css`, then `dash-app.css` |

```bash
bun install
bun run dev                 # http://localhost:4042
bun run build && bun run start
```

## The app

Every screen is rendered on the server from the API. A `page.tsx` checks the session, loads the data and renders one view; the interactive parts are client components at the leaves. No screen shows sample data: what the API cannot answer is left out.

| Screens | Routes |
|---|---|
| Home and repositories | `/dashboard`, `/dashboard/repositories`, `/new`, `/{owner}` |
| Across repositories | `/actions`, `/change-requests` |
| Settings | `/settings/account`, `/settings/runners`, `/settings/integrations`, `/device` |
| A repository | `/{owner}/{repo}` and, under it, `tree`, `blob`, `commits`, `commit`, `branches`, `compare` |
| Its change requests | `crs`, `crs/new`, `cr/{n}` |
| Its runs | `actions`, `actions/runs/{n}` (`?job=`, `&log=1` for a job's log), `actions/workflows` |
| Its rules and settings | `review/rules`, `settings/{rules,secrets,runners,github,access}` |

`/profile`, `/repo-new`, `/run`, `/workflows` and `/change-request` are old addresses that redirect.

- `public/css/dash.css` is the approved design's stylesheet, copied as it is. Do not edit it. `public/css/dash-app.css` holds what the design has no rule for: menus, dialogs, the merge box, diffs, narrow screens.
- The app is light only. Type is Host Grotesk and Geist Mono.
- Account and repository URLs come from `src/lib/paths.ts`.
- Push instructions shown before a repository exists use `LORX_GIT_ORIGIN` (e.g. `https://git.lorx.space`); unset, the API origin with `api.` swapped for `git.`.

## Checking a change

`scripts/app-local.mjs` starts a throwaway Lorx with something on every screen: a real server, a real runner, repositories with history, runs, change requests and an empty repository. It needs `cargo build -p lorx-server`, `bit` on the path and `bun run build`.

```bash
node scripts/app-local.mjs     # http://localhost:4097, until Ctrl-C
bun run shots                  # every signed-in screen at 1440, 820 and 390 px, into verify-out/app/
PAGES=run,cr WIDTHS=390 bun run shots
```

`shots` fails on a bad status, a console error or a page wider than its window.

```bash
bun run test:unit              # Markdown, routes, client addresses, no sample data
bun run test:actions-view      # the run screens' logic
bun run test:interactions      # sign-in pages and the app shell, on a stub API
bun run test:mobile            # no page is wider than a phone or tablet, on a stub API
bun run test:worker-query      # queries reach the API unchanged, on the built Cloudflare Worker (after cf:build)
bun run test:design            # the public site against its design (BASE=…)
node scripts/e2e-<name>.mjs    # auth, rules, readme, review, live-log: each starts its own server
```

`e2e-repos.mjs`, `e2e-account.mjs` and `e2e-actions.mjs` take an address and a test account; each file's header says how.

## The old marketing converter

`convert`, `sync` and `verify` regenerate and compare the marketing pages of the first handoff (`design-source/`). The public site was redesigned by hand in #137, so `bun run convert` now overwrites hand-edited files (`RegisterView.tsx`) and brings back a removed `docs` route. Do not run it without checking its diff.

`public/css/*.css` are served as-is rather than bundled: Next's CSS compiler rewrites `oklch()` colours, which changes `color-mix()` results.
