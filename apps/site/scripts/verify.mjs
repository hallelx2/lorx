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
import { wiredPairs as pairsFor, toPort, restoreDesignText, liveScreens } from "./wired-text.mjs";
import { startStubApi, SESSION_COOKIE } from "./stub-api.mjs";
import { createServer } from "node:http";
import { readFile, mkdir, writeFile } from "node:fs/promises";
import { readFileSync } from "node:fs";
import { join, extname } from "node:path";

const ROOT = new URL("..", import.meta.url).pathname;
const OUT = join(ROOT, "verify-out");
const DESIGN_PORT = 4043, SITE_PORT = 4044;
const THRESHOLD = Number(process.env.MAX_DIFF ?? 0.1); // percent of pixels allowed to differ


// Every screen the handoff defines: the marketing pages, plus the app screens listed in design-source/app.html.
const SITE = { home: ["index.html", "/"], product: ["product.html", "/product"], pricing: ["pricing.html", "/pricing"], docs: ["docs.html", "/docs"], about: ["about.html", "/about"], company: ["company.html", "/company"], register: ["register.html", "/register"] };
const ROUTES = Object.fromEntries(
  [...readFileSync(join(ROOT, "src/module/app/routes.ts"), "utf8").matchAll(/^  "?([a-z-]+)"?: "(\/[^"]*)",?$/gm)].map((m) => [m[1], m[2]]),
);
const APP = Object.fromEntries(
  [...readFileSync(join(ROOT, "design-source/app.html"), "utf8").matchAll(/\['([a-z-]+)\.html([^']*)', '([^']+)'/g)].map(([, file, rest, title]) => {
    const key = `app:${file}${rest}`.replace(/[?#=&/.]+/g, "-").replace(/-$/, "");
    return [key, [`${file}.html${rest}`, `${ROUTES[file]}${rest}`, title]];
  }),
);
const ALL = { ...SITE, ...APP };
// Screens on real data are checked end to end (scripts/e2e-repos.mjs), not against the design's sample.
const LIVE = liveScreens(ROOT);
const isLive = (k) => k.startsWith("app:") && LIVE.has(ALL[k][0].replace(/\.html.*$/, ""));
const pages = (process.env.PAGES?.split(",") ?? Object.keys(ALL).filter((k) => !isLive(k))).flatMap((k) => (k === "app" ? Object.keys(APP).filter((a) => !isLive(a)) : k === "site" ? Object.keys(SITE) : [k])).map((k) => {
  if (!ALL[k]) throw new Error(`unknown page ${k}; known: ${Object.keys(ALL).join(", ")}`);
  return [k, ...ALL[k]];
});
const widths = (process.env.WIDTHS ?? "1440,1024,768,390").split(",").map(Number);
const themes = (process.env.THEMES ?? "light,dark").split(",");
// Adds ?shot&theme= before any #hash, as the design's showcase does.
const withParams = (u, theme) => {
  const [p, h] = u.split("#");
  return `${p}${p.includes("?") ? "&" : "?"}shot&theme=${theme}${h ? "#" + h : ""}`;
};

const TYPES = { ".html": "text/html", ".css": "text/css", ".js": "text/javascript", ".svg": "image/svg+xml", ".woff2": "font/woff2", ".jpg": "image/jpeg", ".png": "image/png", ".md": "text/markdown" };
const design = createServer(async (req, res) => {
  const path = join(ROOT, "design-source", decodeURIComponent(new URL(req.url, "http://x").pathname));
  try {
    res.writeHead(200, { "content-type": TYPES[extname(path)] ?? "application/octet-stream" }).end(await readFile(path));
  } catch {
    res.writeHead(404).end();
  }
}).listen(DESIGN_PORT);

// SITE_URL=https://lorx.space bun run verify checks a deployment instead of a local build.
// App pages there need a real signed-in session: sign in to a test account and pass its session
// cookie as VERIFY_SESSION=<name>=<value> (never commit it). Without one, only the marketing
// pages can be checked.
const SITE_BASE = process.env.SITE_URL ?? `http://localhost:${SITE_PORT}`;
const SITE_ORIGIN = SITE_BASE;
let session = SESSION_COOKIE;
if (process.env.SITE_URL) {
  const given = process.env.VERIFY_SESSION;
  if (given) {
    const at = given.indexOf("=");
    session = { name: given.slice(0, at), value: given.slice(at + 1) };
  } else if (pages.some(([k]) => k.startsWith("app:"))) {
    console.error("SITE_URL checks app pages only with VERIFY_SESSION=<cookie name>=<value> from a signed-in test account; or run PAGES=site.");
    process.exit(2);
  }
}
const stubApi = process.env.SITE_URL ? { close() {} } : startStubApi(4047);
const site = process.env.SITE_URL ? null : spawn("bunx", ["next", "start", "-p", String(SITE_PORT)], { cwd: ROOT, stdio: "ignore", env: { ...process.env, LORX_API_ORIGIN: stubApi.origin } });
for (let i = 0; ; i++) {
  try {
    if ((await fetch(`${SITE_BASE}/`)).ok) break;
  } catch {}
  if (i > 60) throw new Error("site did not start");
  await new Promise((r) => setTimeout(r, 500));
}

await mkdir(OUT, { recursive: true });
const browser = await chromium.launch();
const report = [];
let failed = false;

async function shoot(ctx, url, errors, restore = []) {
  const page = await ctx.newPage();
  page.on("console", (m) => m.type() === "error" && errors?.push(m.text()));
  page.on("pageerror", (e) => errors?.push(String(e)));
  // Random IDs (request IDs, one-time tokens) come from crypto.getRandomValues: make them the same on both sides.
  await page.addInitScript(() => {
    crypto.getRandomValues = (arr) => {
      for (let i = 0; i < arr.length; i++) arr[i] = (i * 37 + 11) & 255;
      return arr;
    };
  });
  // Freeze time so clocks, greetings and ticking durations render identically on both sides.
  await page.clock.install({ time: new Date("2026-09-23T10:00:00") });
  await page.goto(url, { waitUntil: "networkidle" });
  await page.evaluate(() => document.fonts.ready);
  await page.clock.runFor(3000);
  await page.waitForTimeout(300);
  // SMIL spinners are not stopped by the CSS animation switch; pause them at t=0.
  await page.evaluate(() => document.querySelectorAll("svg").forEach((s) => { s.pauseAnimations?.(); s.setCurrentTime?.(0); }));
  const text = await page.evaluate(() => document.querySelector("main")?.innerText.replace(/\s+/g, " ").trim());
  if (restore.length) await page.evaluate(restoreDesignText, restore);
  const png = await page.screenshot({ fullPage: true, animations: "disabled" });
  await page.close();
  return { png, text };
}

// Screens live on the API (src/lib/data-source.ts, LIVE) render the account's real data and say
// plainly what the server cannot do yet, so they no longer match the design's examples pixel for
// pixel. They are checked by test:app (against the stand-in API) and e2e-account instead.
const LIVE = new Set([...(readFileSync(join(ROOT, "src/lib/data-source.ts"), "utf8").match(/const LIVE[^[]*\[([^\]]*)\]/)?.[1] ?? "").matchAll(/"([a-z-]+)"/g)].map((m) => m[1]));
for (const [key, file, route] of pages) {
  if (LIVE.has(file.replace(/\.html.*$/, ""))) {
    console.log(`skip ${key}: live on the API (checked by test:app and e2e-account)`);
    continue;
  }
  for (const width of widths) {
    for (const theme of themes) {
      const ctx = await browser.newContext({ viewport: { width, height: 900 }, deviceScaleFactor: 1, reducedMotion: "reduce" });
  await ctx.addCookies([{ ...session, url: SITE_ORIGIN }]);
      const errors = [];
      const d = await shoot(ctx, `http://localhost:${DESIGN_PORT}/site/${withParams(file, theme)}`);
      const p = await shoot(ctx, `${SITE_BASE}${withParams(route, theme)}`, errors, pairsFor(key, SITE_BASE));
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
      const name = `${key.replace(":", "-")}-${width}-${theme}`;
      await writeFile(join(OUT, `${name}-design.png`), d.png);
      await writeFile(join(OUT, `${name}-port.png`), p.png);
      await writeFile(join(OUT, `${name}-diff.png`), PNG.sync.write(diff));

      const designText = toPort(d.text ?? "", pairsFor(key, SITE_BASE));
      const row = { page: key, width, theme, diffPct: +pct.toFixed(3), heights: [a.height, b.height], textMatch: designText === p.text, errors };
      const ok = pct <= THRESHOLD && row.textMatch && a.height === b.height && errors.length === 0;
      if (!ok) failed = true;
      report.push({ ...row, ok });
      console.log(`${ok ? "PASS" : "FAIL"} ${name.padEnd(22)} diff ${row.diffPct}%  height ${a.height}/${b.height}  text ${row.textMatch ? "same" : "DIFFERS"}${errors.length ? `  errors: ${errors.join(" | ").slice(0, 200)}` : ""}`);
    }
  }
}

await writeFile(join(OUT, "report.json"), JSON.stringify(report, null, 2));
await browser.close();
site?.kill(); stubApi.close();
design.close();
console.log(failed ? "\nFAILED: see verify-out/" : `\nAll ${report.length} comparisons within ${THRESHOLD}%`);
process.exit(failed ? 1 : 0);
