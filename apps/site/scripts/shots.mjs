// Every signed-in screen on real data, at the design's size and on a phone and a tablet: fails on a
// server error, a console error or a page wider than its window, and leaves a picture of each in
// verify-out/app/ to set beside the design's render of it.
//
//   node scripts/app-local.mjs &            # a seeded Lorx (once it says "ready")
//   node scripts/shots.mjs                  # or PAGES=home,run WIDTHS=1440 node scripts/shots.mjs
import { chromium } from "playwright";
import { mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { state } from "./app-local.mjs";

const OUT = fileURLToPath(new URL("../verify-out/app/", import.meta.url));
mkdirSync(OUT, { recursive: true });
const { site, user, repo, cr, sha, cookies } = state();
const R = `/${user}/${repo}`;
const SCREENS = {
  home: "/dashboard", repos: "/dashboard/repositories", crs: "/change-requests", runs: "/actions", integrations: "/settings/integrations",
  runners: "/settings/runners", "account-tokens": "/settings/account#tokens", device: "/device", "new-repo": "/new", profile: `/${user}`,
  repo: R, "repo-empty": `/${user}/fresh`, "repo-no-readme": `/${user}/notes`, tree: `${R}/tree/main/src`, blob: `${R}/blob/main/src/queue.rs`, blame: `${R}/blob/main/src/queue.rs?blame=1`,
  "blob-md": `${R}/blob/main/README.md`, commits: `${R}/commits`, commit: `${R}/commit/${sha}`, branches: `${R}/branches`, compare: `${R}/compare/main...retry-backoff`,
  "repo-crs": `${R}/crs`, cr: `${R}/cr/${cr}#files`, "cr-conversation": `${R}/cr/${cr}`, "cr-new": `${R}/crs/new?head=store-fixme`, "review-rules": `${R}/review/rules`,
  "repo-runs": `${R}/actions`, workflows: `${R}/actions/workflows`, run: `${R}/actions/runs/3`, "run-failed": `${R}/actions/runs/4`, "run-logs": `${R}/actions/runs/3?job=build&log=1`, "runs-empty": `/${user}/notes/actions`,
  settings: `${R}/settings`, "settings-rules": `${R}/settings/rules`, "settings-access": `${R}/settings/access`, "settings-secrets": `${R}/settings/secrets`, "settings-runners": `${R}/settings/runners`, "settings-github": `${R}/settings/github`,
  "not-found": `${R}/blob/main/nope`,
};
const pick = process.env.PAGES?.split(",") ?? Object.keys(SCREENS);
const widths = (process.env.WIDTHS ?? "1440,820,390").split(",").map(Number);

const browser = await chromium.launch({ chromiumSandbox: true });
let failed = 0;
const jobs = pick.flatMap((name) => widths.map((width) => ({ name, width })));
async function worker() {
  for (let job; (job = jobs.shift()); ) {
    const { name, width } = job;
    const ctx = await browser.newContext({ viewport: { width, height: width === 1440 ? 1100 : 900 }, deviceScaleFactor: width === 1440 ? 2 : 1, reducedMotion: "reduce" });
    await ctx.addCookies(cookies);
    // A visitor's clock is never the server's: text worked out from it on both sides fails to hydrate.
    await ctx.addInitScript(() => {
      const now = Date.now;
      Date.now = () => now() + 90_000;
    });
    const page = await ctx.newPage();
    const errors = [];
    page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
    page.on("pageerror", (e) => errors.push(String(e)));
    const res = await page.goto(site + SCREENS[name], { waitUntil: "load" });
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(400);
    const wide = await page.evaluate(() => {
      const W = innerWidth;
      if (document.documentElement.scrollWidth <= W) return null;
      const out = [...document.querySelectorAll("body *")].filter((e) => e.getBoundingClientRect().right > W + 0.5 && getComputedStyle(e).position !== "fixed");
      return `${document.documentElement.scrollWidth}px: ${out.filter((e) => !out.some((o) => o !== e && e.contains(o))).slice(0, 3).map((e) => `${e.parentElement.className} > ${e.tagName.toLowerCase()}.${e.className}`).join(" | ")}`;
    });
    // The menus that scroll sideways on a phone open with the current entry in view.
    const cut = await page.evaluate(() =>
      [...document.querySelectorAll(".snav [aria-current='page'], .tabs [aria-current='page']")]
        .filter((e) => {
          const [t, n] = [e.getBoundingClientRect(), e.closest("nav").getBoundingClientRect()];
          return t.width && (t.left < n.left - 1 || t.right > n.right + 1);
        })
        .map((e) => e.textContent.trim())
        .join(", "),
    );
    const want = name === "not-found" ? 404 : 200;
    const real = errors.filter((e) => !(want === 404 && /status of 404/.test(e)));
    const problems = [res.status() !== want && `status ${res.status()}`, wide && `wider than the window (${wide})`, cut && `current tab cut off (${cut})`, real.length && `console: ${real[0].slice(0, 300)}`].filter(Boolean);
    if (problems.length) failed++;
    console.log(`${problems.length ? "FAIL" : "ok  "} ${name} @${width}${problems.length ? ` ${problems.join("; ")}` : ""}`);
    await page.screenshot({ path: `${OUT}${name}-${width}.png`, fullPage: width !== 1440 });
    await ctx.close();
  }
}
await Promise.all([worker(), worker(), worker(), worker()]);
await browser.close();
console.log(failed ? `\n${failed} failed` : "\nevery screen renders, fits and logs no error");
process.exit(failed ? 1 : 0);
