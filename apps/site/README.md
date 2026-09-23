# apps/site

The Lorx web frontend (lorx.hallelx2.com): the marketing site and the app, ported from the OpenDesign handoff in `design-source/`.

| Surface | Routes | Type | Styles |
|---|---|---|---|
| Marketing, `src/app/(marketing)` | `/`, `/product`, `/pricing`, `/docs`, `/about`, `/company`, `/register` | Urbanist | `lorx.css` |
| App, `src/app/(app)` | `/dashboard`, `/repo`, `/repo-new`, `/change-requests`, `/change-request`, `/issues`, `/issue`, `/projects`, `/actions`, `/run`, `/workflows`, `/inbox`, `/agents`, `/profile`, `/org`, `/settings/{general,access,rules,secrets,webhooks,runners}` | Geist, Geist Mono | `lorx.css` + `app.css` |

The old `page.html` URLs from the handoff redirect to these routes. Query and hash states from the design work the same way (`/repo?path=…`, `/issues?view=board`, `/run?fail`, `/change-request#files`, `/workflows#templates`).

```bash
bun install
bun run dev                 # http://localhost:4042
bun run build && bun run start
```

## Keeping it identical to the design

The handoff is the source of truth. Pages, page CSS, page scripts, route files, the icon sprites and the brand mark are generated from it; do not edit files marked `GENERATED`.

```bash
bun run sync                # pull the latest handoff from OpenDesign and regenerate
bun run verify              # every screen x 4 widths x 2 themes, pixel diff against the handoff
bun run test:interactions   # marketing site interactions (DEV=1 for `next dev`)
bun run test:app            # app: replays interactions on the handoff and the port, diffs the state
```

`verify` writes screenshots and diffs to `verify-out/` and fails above 0.1% differing pixels, on any text difference in `<main>`, or on any console error. `PAGES=site`, `PAGES=app` or `PAGES=app:run-fail` narrow it; `SITE_URL=https://lorx.hallelx2.com` checks a deployment.

Hand-written parts, to update by hand if the design changes them:

- Marketing: `src/module/site/components/{Nav,Footer}.tsx` (nav and footer templates in `js/lorx.js`) and `src/module/site/behaviors/site.ts` (the rest of `js/lorx.js`).
- App: `src/module/app/components/{AppBar,RepoHeader,SettingsNav,AppDialogs}.tsx` (templates in `js/app.js`) and `src/module/app/behaviors/app.ts` (the rest of `js/app.js`).
- Adding a page to the design means adding one line to `MODULES` in `scripts/convert.mjs`.

`public/css/*.css` are served as-is rather than bundled: Next's CSS compiler rewrites `oklch()` colours, which changes `color-mix()` results.

The app renders the design's mock data. Each screen moves to the lorx-server API as its endpoints land.
