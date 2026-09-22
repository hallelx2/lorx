# apps/site

The Lorx marketing website (lorx.hallelx2.com), a Next.js port of the design handoff in `design-source/`.

```bash
bun install
bun run dev                 # http://localhost:4042
bun run build && bun run start
```

## Keeping it identical to the design

The handoff is the source of truth. Pages, page CSS, page scripts, the icon sprite and the brand mark are generated from it; do not edit files marked `GENERATED`.

```bash
bun run sync                # pull the latest handoff from OpenDesign and regenerate
bun run verify              # 7 pages x 4 widths x 2 themes, pixel diff against the handoff
bun run test:interactions   # every interaction, against `next start` (DEV=1 for `next dev`)
```

`verify` writes screenshots and diffs to `verify-out/`. It fails above 0.1% differing pixels, on any text difference in `<main>`, or on any console error.

Hand-written parts: `src/module/site/components/{Nav,Footer}.tsx` (from the nav and footer templates in `js/lorx.js`) and `src/module/site/behaviors/site.ts` (the rest of `js/lorx.js`). If the design changes `js/lorx.js`, port that change by hand.

`public/css/lorx.css` is served as-is rather than bundled: Next's CSS compiler rewrites `oklch()` colours, which changes `color-mix()` results.
