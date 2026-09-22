// Fidelity check: the Next.js port against the design handoff, pixel by pixel.
//
// Serves design-source/ as static files, starts the built site, and for every
// page x width x theme takes a full-page screenshot of both, diffs them, and
// compares the visible text of <main>. Also fails on console errors in the port.
//
//   bun run build && bun run verify            # all pages
//   PAGES=home,docs WIDTHS=390 bun run verify  # a subset
//
// Output: verify-out/<page>-<width>-<theme>-{design,port,diff}.png and report.json
import { chromium } from "playwright";
import { PNG } from "pngjs";
import pixelmatch from "pixelmatch";
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { readFile, mkdir, writeFile } from "node:fs/promises";
import { join, extname } from "node:path";

const ROOT = new URL("..", import.meta.url).pathname;
const OUT = join(ROOT, "verify-out");
const DESIGN_PORT = 4043, SITE_PORT = 4044;
const THRESHOLD = Number(process.env.MAX_DIFF ?? 0.1); // percent of pixels allowed to differ

const ALL = { home: ["index.html", "/"], product: ["product.html", "/product"], pricing: ["pricing.html", "/pricing"], docs: ["docs.html", "/docs"], about: ["about.html", "/about"], company: ["company.html", "/company"], register: ["register.html", "/register"] };
const pages = (process.env.PAGES?.split(",") ?? Object.keys(ALL)).map((k) => [k, ...ALL[k]]);
const widths = (process.env.WIDTHS ?? "1440,1024,768,390").split(",").map(Number);
const themes = (process.env.THEMES ?? "light,dark").split(",");

const TYPES = { ".html": "text/html", ".css": "text/css", ".js": "text/javascript", ".svg": "image/svg+xml", ".woff2": "font/woff2", ".jpg": "image/jpeg", ".png": "image/png", ".md": "text/markdown" };
const design = createServer(async (req, res) => {
  const path = join(ROOT, "design-source", decodeURIComponent(new URL(req.url, "http://x").pathname));
  try {
    res.writeHead(200, { "content-type": TYPES[extname(path)] ?? "application/octet-stream" }).end(await readFile(path));
  } catch {
    res.writeHead(404).end();
  }
}).listen(DESIGN_PORT);

// SITE_URL=https://lorx.hallelx2.com bun run verify checks a deployment instead of a local build.
const SITE = process.env.SITE_URL ?? `http://localhost:${SITE_PORT}`;
const site = process.env.SITE_URL ? null : spawn("bunx", ["next", "start", "-p", String(SITE_PORT)], { cwd: ROOT, stdio: "ignore" });
for (let i = 0; ; i++) {
  try {
    if ((await fetch(`${SITE}/`)).ok) break;
  } catch {}
  if (i > 60) throw new Error("site did not start");
  await new Promise((r) => setTimeout(r, 500));
}

await mkdir(OUT, { recursive: true });
const browser = await chromium.launch();
const report = [];
let failed = false;

async function shoot(ctx, url, errors) {
  const page = await ctx.newPage();
  page.on("console", (m) => m.type() === "error" && errors?.push(m.text()));
  page.on("pageerror", (e) => errors?.push(String(e)));
  await page.goto(url, { waitUntil: "networkidle" });
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(400);
  const text = await page.evaluate(() => document.querySelector("main")?.innerText.replace(/\s+/g, " ").trim());
  const png = await page.screenshot({ fullPage: true, animations: "disabled" });
  await page.close();
  return { png, text };
}

for (const [key, file, route] of pages) {
  for (const width of widths) {
    for (const theme of themes) {
      const ctx = await browser.newContext({ viewport: { width, height: 900 }, deviceScaleFactor: 1, reducedMotion: "reduce" });
      const errors = [];
      const d = await shoot(ctx, `http://localhost:${DESIGN_PORT}/site/${file}?shot&theme=${theme}`);
      const p = await shoot(ctx, `${SITE}${route}?shot&theme=${theme}`, errors);
      await ctx.close();

      const a = PNG.sync.read(d.png), b = PNG.sync.read(p.png);
      const w = Math.max(a.width, b.width), h = Math.max(a.height, b.height);
      const pad = (img) => {
        if (img.width === w && img.height === h) return img;
        const out = new PNG({ width: w, height: h });
        PNG.bitblt(img, out, 0, 0, img.width, img.height, 0, 0);
        return out;
      };
      const pa = pad(a), pb = pad(b), diff = new PNG({ width: w, height: h });
      const px = pixelmatch(pa.data, pb.data, diff.data, w, h, { threshold: 0.1 });
      const pct = (px / (w * h)) * 100;
      const name = `${key}-${width}-${theme}`;
      await writeFile(join(OUT, `${name}-design.png`), d.png);
      await writeFile(join(OUT, `${name}-port.png`), p.png);
      await writeFile(join(OUT, `${name}-diff.png`), PNG.sync.write(diff));

      const row = { page: key, width, theme, diffPct: +pct.toFixed(3), heights: [a.height, b.height], textMatch: d.text === p.text, errors };
      const ok = pct <= THRESHOLD && row.textMatch && a.height === b.height && errors.length === 0;
      if (!ok) failed = true;
      report.push({ ...row, ok });
      console.log(`${ok ? "PASS" : "FAIL"} ${name.padEnd(22)} diff ${row.diffPct}%  height ${a.height}/${b.height}  text ${row.textMatch ? "same" : "DIFFERS"}${errors.length ? `  errors: ${errors.join(" | ").slice(0, 200)}` : ""}`);
    }
  }
}

await writeFile(join(OUT, "report.json"), JSON.stringify(report, null, 2));
await browser.close();
site?.kill();
design.close();
console.log(failed ? "\nFAILED: see verify-out/" : `\nAll ${report.length} comparisons within ${THRESHOLD}%`);
process.exit(failed ? 1 : 0);
