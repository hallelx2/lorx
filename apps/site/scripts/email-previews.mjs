// Screenshots the email previews written by the lorx-server `email_previews` test, at a phone
// and a desktop width, with this site's public/ folder serving the logo.
//   LORX_EMAIL_PREVIEW_DIR=/tmp/lorx-mail node scripts/email-previews.mjs
import { chromium } from "playwright";
import { createServer } from "node:http";
import { readFile, readdir } from "node:fs/promises";
import { join, extname } from "node:path";

const ROOT = new URL("..", import.meta.url).pathname;
const DIR = process.env.LORX_EMAIL_PREVIEW_DIR;
if (!DIR) throw new Error("set LORX_EMAIL_PREVIEW_DIR");
const PORT = Number(process.env.PORT ?? 4071);
const server = createServer(async (req, res) => {
  const path = decodeURIComponent(new URL(req.url, "http://x").pathname);
  try {
    const file = path.startsWith("/_mail/") ? join(DIR, path.slice(7)) : join(ROOT, "public", path);
    const type = { ".png": "image/png", ".html": "text/html; charset=utf-8" }[extname(file)] ?? "application/octet-stream";
    res.writeHead(200, { "content-type": type }).end(await readFile(file));
  } catch {
    res.writeHead(404).end();
  }
}).listen(PORT);
const browser = await chromium.launch({ chromiumSandbox: true });
for (const name of (await readdir(DIR)).filter((f) => f.endsWith(".html"))) {
  for (const [label, width] of [["phone", 390], ["desktop", 900]]) {
    const page = await browser.newPage({ viewport: { width, height: 800 }, deviceScaleFactor: 2 });
    await page.goto(`http://localhost:${PORT}/_mail/${name}`, { waitUntil: "networkidle" });
    await page.screenshot({ path: join(DIR, `${name.replace(".html", "")}-${label}.png`), fullPage: true });
    await page.close();
  }
}
await browser.close();
server.close();
console.log(`screenshots in ${DIR}`);
