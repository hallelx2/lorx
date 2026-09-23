// Pages wired to the API show real values where the design shows examples. Each entry is an
// exact [design, port] substitution, applied per text node. The design checks (verify,
// test:app) accept these differences and nothing else: the text check applies them to the
// design's text, and the pixel and state checks reverse them in the port first, so a value of
// a different length (a localhost origin) can neither hide nor fake a layout difference.
// `{SITE}` is the origin the checked site runs at.
export const WIRED_TEXT = {
  "app:device": [
    ["https://lorx.dev", "{SITE}"],
    ["WDJB-MJHT", "XXXX-XXXX"],
  ],
};

/** The [design, port] pairs for a page, with `{SITE}` filled in. */
export const wiredPairs = (key, site) => (WIRED_TEXT[key] ?? []).map(([from, to]) => [from, to.replaceAll("{SITE}", site)]);

/** Design text → what the port should show. */
export const toPort = (text, pairs) => pairs.reduce((t, [design, port]) => t.replaceAll(design, port), text);

/** Port text → design text. */
export const toDesign = (text, pairs) => pairs.reduce((t, [design, port]) => t.replaceAll(port, design), text);

/** Rewrites the page's text nodes from the port's values back to the design's (run in the page). */
export function restoreDesignText(pairs) {
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode(); n; n = walk.nextNode()) {
    for (const [design, port] of pairs) if (n.data.includes(port)) n.data = n.data.replaceAll(port, design);
  }
}
