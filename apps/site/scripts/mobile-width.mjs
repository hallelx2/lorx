// No page is wider than the phone or tablet (HAL-1637). A page whose content overflows the viewport makes
// mobile browsers lay it out wider and zoom out, so it fills only part of the screen. At each
// width, every route must have documentElement.scrollWidth === innerWidth; a failure names the
// elements that stick out and are not clipped by an ancestor.
//
//   bun run build && bun run test:mobile              # marketing and app pages, on the stub API
//   BASE=https://lorx.space bun run test:mobile       # the live site, signed out
//   ROUTES=/,/pricing WIDTHS=360 bun run test:mobile  # a subset
import { chromium } from "playwright";
import { spawn } from "node:child_process";
import { startStubApi, SESSION_COOKIE } from "./stub-api.mjs";

const ROOT = new URL("..", import.meta.url).pathname;
const PORT = Number(process.env.SITE_PORT ?? 4047);
const live = process.env.BASE;
const BASE = live ?? `http://localhost:${PORT}`;
// Phones, then tablets in portrait and landscape.
const WIDTHS = (process.env.WIDTHS ?? "320,360,390,430,768,820,1024,1180").split(",").map(Number);

// Signed out: the marketing site and the pages a visitor can reach.
const PUBLIC = ["/", "/pricing", "/product", "/about", "/company", "/docs", "/docs/ci/workflows", "/docs/bit/reference", "/sign-up", "/sign-in"];
// Signed in (the stub's session): the app's screens outside a repository. shots.mjs measures those
// inside one, on a real server with real content.
const APP = [
  "/dashboard", "/dashboard/repositories", "/actions", "/change-requests", "/new", "/device",
  "/settings/account", "/settings/runners", "/settings/integrations", "/settings/integrations/github", "/hallelx2",
];
const pick = process.env.ROUTES?.split(",");
const routes = (list) => (pick ? list.filter((r) => pick.includes(r)) : list);

let stub, server, browser;
const stop = async () => {
  await browser?.close();
  server?.kill();
  stub?.close?.();
};
let failures = 0;

async function measure(ctx, path, width) {
  const page = await ctx.newPage();
  await page.setViewportSize({ width, height: 800 });
  const res = await page.goto(BASE + path, { waitUntil: "networkidle" });
  const out = await page.evaluate(() => {
    const W = innerWidth;
    const clipped = (e) => {
      for (let x = e.parentElement; x && x !== document.body; x = x.parentElement) {
        if (getComputedStyle(x).overflowX !== "visible") return true;
      }
      return false;
    };
    const name = (e) =>
      e.tagName.toLowerCase() + (e.classList.length ? "." + [...e.classList].slice(0, 3).join(".") : "") + (e.dataset.odId ? `[${e.dataset.odId}]` : "");
    const sticking = [...document.querySelectorAll("body *")].filter((e) => {
      const r = e.getBoundingClientRect();
      return r.width > 0 && (r.right > W + 0.5 || r.left < -0.5) && !clipped(e) && getComputedStyle(e).position !== "fixed";
    });
    const leaves = sticking.filter((e) => !sticking.some((o) => o !== e && e.contains(o)));
    return {
      W,
      sw: document.documentElement.scrollWidth,
      where: leaves.slice(0, 6).map((e) => {
        const r = e.getBoundingClientRect();
        return `${Math.round(r.left)}..${Math.round(r.right)} ${name(e.parentElement)} > ${name(e)}`;
      }),
    };
  });
  await page.close();
  return { status: res?.status(), ...out };
}

/** Pages measured at once: enough to finish in about a minute, few enough not to starve each other. */
const AT_ONCE = Number(process.env.AT_ONCE ?? 6);

async function run(list, ctx, label) {
  const todo = routes(list).flatMap((path) => WIDTHS.map((w) => [path, w]));
  const worker = async () => {
    for (let next; (next = todo.shift()); ) {
      const [path, w] = next;
      const m = await measure(ctx, path, w);
      if (m.sw > m.W || !m.status || m.status >= 400) {
        failures++;
        console.log(`FAIL ${label} ${path} @${w}: ${m.sw}px wide (status ${m.status})\n     ${m.where.join("\n     ")}`);
      } else {
        console.log(`PASS ${label} ${path} @${w}`);
      }
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, worker));
}

try {
  if (!live) {
    // A server already on the port would answer for a stale build: refuse it.
    if (await fetch(BASE).then(() => true, () => false)) throw new Error(`something is already listening on ${BASE}; stop it or set SITE_PORT`);
    stub = startStubApi(Number(process.env.STUB_PORT ?? 4054));
    server = spawn("bunx", ["next", process.env.DEV ? "dev" : "start", "-p", String(PORT)], {
      cwd: ROOT,
      stdio: "ignore",
      env: { ...process.env, LORX_API_ORIGIN: stub.origin },
    });
    for (let i = 0; ; i++) {
      try {
        if ((await fetch(BASE)).ok) break;
      } catch {}
      if (i > 120) throw new Error("server did not start");
      await new Promise((r) => setTimeout(r, 500));
    }
  }
  browser = await chromium.launch({ chromiumSandbox: true });
  await run(PUBLIC, await browser.newContext(), "visitor");
  if (!live) {
    const ctx = await browser.newContext();
    await ctx.addCookies([{ ...SESSION_COOKIE, url: BASE }]);
    await run(APP, ctx, "signed in");
  }
} finally {
  await stop();
}
console.log(failures ? `\n${failures} page widths overflow` : "\nEvery page fits the phone and the tablet.");
process.exit(failures ? 1 : 0);
