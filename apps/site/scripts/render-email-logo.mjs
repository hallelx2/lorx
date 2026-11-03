// Renders the Lorx logo (public/press/lorx-logo.svg) to PNG for email: Gmail shows no SVG and
// no web fonts, so the wordmark is drawn here in the site's own Urbanist and baked in.
//   node scripts/render-email-logo.mjs   ->  public/press/lorx-logo-email.png (3x, 360x96 CSS px)
import { chromium } from "playwright";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const ROOT = new URL("..", import.meta.url).pathname;
const svg = readFileSync(join(ROOT, "public/press/lorx-logo.svg"), "utf8");
const font = readFileSync(join(ROOT, "public/fonts/urbanist-latin.woff2")).toString("base64");
const browser = await chromium.launch({ chromiumSandbox: true });
const page = await browser.newPage({ viewport: { width: 180, height: 48 }, deviceScaleFactor: 3 });
await page.setContent(`<!doctype html><style>
  @font-face { font-family: Urbanist; src: url(data:font/woff2;base64,${font}) format("woff2"); font-weight: 100 900; }
  html, body { margin: 0; background: transparent; } svg { display: block; width: 180px; height: 48px; }
</style>${svg}`);
await page.evaluate(() => document.fonts.ready);
await page.screenshot({ path: join(ROOT, "public/press/lorx-logo-email.png"), omitBackground: true, clip: { x: 0, y: 0, width: 180, height: 48 } });
await browser.close();
console.log("wrote public/press/lorx-logo-email.png");
