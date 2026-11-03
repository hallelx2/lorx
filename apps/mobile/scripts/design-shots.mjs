// Renders each design page's phone screen (the 390x844 .screen) at 3x, light and dark,
// as the reference the Android build is compared against. Output: .verify/design/<name>-<theme>.png
//   node scripts/design-shots.mjs [name ...]
import { mkdirSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..");
// Playwright lives with the web app's tooling; reuse it rather than adding a second copy
const require = createRequire(join(root, "../site/package.json"));
const { chromium } = require("playwright");

export const PAGES = {
  home: "home.html",
  inbox: "inbox.html",
  search: "search.html",
  profile: "profile.html",
  user: "profile.html?u=women-44",
  repo: "repo.html",
  list: "list.html",
  code: "code.html",
  cr: "cr.html",
  run: "run.html",
  "issue-LX-123": "issue.html?id=LX-123",
  "issue-LX-131": "issue.html?id=LX-131",
  "issue-LX-127": "issue.html?id=LX-127",
  agent: "agent.html",
};

const only = process.argv.slice(2);
const out = join(root, ".verify/design");
mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ chromiumSandbox: true });
for (const theme of ["light", "dark"]) {
  const ctx = await browser.newContext({ viewport: { width: 414, height: 868 }, deviceScaleFactor: 3, colorScheme: theme });
  for (const [name, path] of Object.entries(PAGES)) {
    if (only.length && !only.includes(name)) continue;
    const page = await ctx.newPage();
    const url = pathToFileURL(join(root, "design-source/mobile", path.split("?")[0])).href + `?${path.split("?")[1] ?? ""}&theme=${theme}&embed`;
    await page.goto(url);
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(700);
    await page.locator(".screen").screenshot({ path: join(out, `${name}-${theme}.png`), animations: "disabled" });
    await page.close();
  }
  await ctx.close();
}
await browser.close();
console.log(`wrote ${out}`);
