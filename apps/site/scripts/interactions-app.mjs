// Differential behaviour check for the app: every scenario runs against the design
// handoff and against the port, and after each step the observable state must match
// (main text, toast, open dialogs and menus, pressed/selected/checked/expanded states,
// theme and the page you ended up on).
//
//   bun run build && bun run test:app          # against `next start`
//   DEV=1 bun run test:app                     # against `next dev` (catches double wiring)
//   ONLY=inbox,run bun run test:app            # a subset
import { chromium } from "playwright";
import { spawn } from "node:child_process";
import { startStubApi, SESSION_COOKIE, STUB_PASSWORD, STUB_DEVICE_CODE, STUB_EXPIRED_CODE, REVOKED_SESSION } from "./stub-api.mjs";
import { wiredPairs, toDesign, liveScreens } from "./wired-text.mjs";
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { readFileSync } from "node:fs";
import { join, extname } from "node:path";

const ROOT = new URL("..", import.meta.url).pathname;
// Ports can be moved when another checkout is already using them: DESIGN_PORT, SITE_PORT, STUB_PORT.
const DESIGN_PORT = Number(process.env.DESIGN_PORT ?? 4049), SITE_PORT = Number(process.env.SITE_PORT ?? 4051);
const ROUTES = Object.fromEntries(
  [...readFileSync(join(ROOT, "src/module/app/routes.ts"), "utf8").matchAll(/^  "?([a-z-]+)"?: "(\/[^"]*)",?$/gm)].map((m) => [m[1], m[2]]),
);
const BY_ROUTE = Object.fromEntries(Object.entries(ROUTES).map(([k, r]) => [r, k]));

// step: [action, selector?, arg?]  actions: click, fill, press, tick (advance the clock by ms)
const SCENARIOS = {
  "shell: menus, theme, star, clone": ["repo", [
    ["click", '[data-dd="m-new"]'], ["click", "body", { position: { x: 5, y: 600 } }],
    ["click", '[data-dd="m-notif"]'], ["click", "[data-mark-read]"],
    ["click", "[data-star-repo]"], ["click", "[data-watch]"],
    ["click", '[data-dd="m-clone"]'], ["click", "[data-clone-tabs] button", 1],
    ["click", "[data-theme-btn]"],
    ["press", "Escape"],
  ]],
  "shell: palette search and jump": ["inbox", [["press", "Control+k"], ["fill", "#pq", "issues"], ["press", "ArrowDown"], ["press", "Enter"]], { realtime: true }],
  "shell: keyboard g i": ["inbox", [["press", "g"], ["press", "i"]]],
  "shell: c on /issues opens New issue": ["issues", [["press", "c"]], { realtime: true }],
  "shell: palette search everything from /search": ["search.html?q=lease", [["press", "Control+k"], ["fill", "#pq", "queue"], ["press", "End"], ["press", "Enter"]], { realtime: true }],
  // The new-repository dialog creates repositories for real now (scripts/e2e-repos.mjs checks it).
  "shell: shortcuts": ["inbox", [["press", "?"], ["press", "Escape"]]],
  "dashboard: star, dismiss, rerun": ["dashboard", [["click", "[data-star]"], ["click", "[data-dismiss]"], ["click", "[data-rerun]"]]],
  "repo: open a file from the tree": ["repo", [["click", "[data-go]"]]],
  "repo: file view": ["repo.html?path=crates/lorx-actions/src/planner.rs", [["click", "[data-ln]", 3]]],
  "change-requests: author filter and sort": ["change-requests", [["click", '[data-dd="m-author"]'], ["click", "[data-author]", 1], ["click", '[data-dd="m-sort"]'], ["click", "[data-sort]", 1]]],
  "change-request: checks, findings, files tab": ["change-request", [["click", "[data-toggle-checks]"], ["click", "[data-resolve]"], ["click", "[data-scroll-find]"], ["click", "[data-to-files]"]]],
  "change-request: review menu": ["change-request", [["click", '[data-dd="m-review"]'], ["click", "[data-rv]"]]],
  "issues: board view and new issue": ["issues", [["click", '[data-view="board"]'], ["click", '[data-view="list"]'], ["click", "[data-new-issue]"]]],
  "issues: ?new opens the dialog": ["issues.html?new", []],
  "issue: state and priority": ["issue", [["click", '[data-dd="p-st"]'], ["click", "[data-st]", 1], ["click", '[data-dd="p-pri"]'], ["click", "[data-pri]", 2]]],
  "projects: open a project and set health": ["projects", [["click", "[data-open]"], ["click", "[data-set-h]", 1], ["click", "[data-dr-close]"]]],
  "actions: filter workflows and run menu": ["actions", [["click", "[data-wf]", 1], ["click", '[data-dd^="rm-"]'], ["click", "[data-act]"]]],
  "run: switch job, download artifact": ["run", [["click", "[data-job]", 1], ["click", "[data-dlart]"]]],
  "run: failed run": ["run.html?fail", [["click", "[data-job]", 2]]],
  "workflows: templates and import tabs": ["workflows", [["click", '[aria-controls="p-tpl"]'], ["click", "[data-use]"], ["click", '[aria-controls="p-imp"]']]],
  "inbox: done, save, select": ["inbox", [["click", "[data-save]"], ["click", "[data-done]"], ["click", "[data-pick]"]]],
  "agents: pause and restore": ["agents", [["click", "[data-pause]"], ["click", "[data-restore]"], ["click", "[data-revoke]"]]],
  "agents: ?new opens the dialog": ["agents.html?new", []],
  "profile: tabs": ["profile", [["click", '[aria-controls="p-stars"]']]],
  "org: tabs": ["org", [["click", '[aria-controls="p-people"]'], ["click", '[aria-controls="p-teams"]']]],
  "repo-new: copy the first-push commands": ["repo-new", [["click", "[data-copy-t]"]]],
  "repo-new: import validates the URL": ["repo-new", [["click", "[data-import]"], ["fill", "[data-imp]", "https://github.com/hallelx2/lorx.git"], ["click", "[data-import]"]]],
  "settings-general: switch and danger": ["settings-general", [["click", ".switch"], ["click", "[data-danger]"]]],
  "settings-access: invite dialog and role": ["settings-access", [["click", "[data-invite-open]"], ["press", "Escape"], ["click", "[data-resend]"]]],
  "settings-rules: expand a rule, severity": ["settings-rules", [["click", ".rule > .rh"], ["click", "[data-sev]", 1], ["click", "[data-dry]"]]],
  "settings-secrets: add dialog validation": ["settings-secrets", [["click", "[data-add]"], ["click", "[data-s-save]"], ["click", "[data-reveal]"]]],
  "settings-webhooks: redeliver": ["settings-webhooks", [["click", "[data-d]"], ["click", "[data-redeliver]"]]],
  "search: filter by type and qualifier": ["search.html?q=lease", [["click", "[data-type]", 1], ["click", "[data-qual]"], ["click", "[data-type]", 0]]],
  "search: empty query": ["search", [["click", "[data-recent-q]"]]],
  "compare: run review, then fix the finding": ["compare", [["click", "[data-run-review]"], ["tick", 2400], ["click", "[data-fix]"]]],
  "releases: edit, draft and download": ["releases", [["click", "[data-edit]"], ["press", "Escape"], ["click", "[data-draft]"], ["press", "Escape"], ["click", "[data-dl]"]]],
  // settings-account is live on the API: its checks are the "account (wired)" ones below.
  "settings-org: members, invite, sso": ["settings-org.html#members", [["click", "[data-invite]"], ["press", "Escape"], ["click", "[data-p]", 2]]],
  "settings-org: audit log": ["settings-org.html#audit", []],
  "device: code flow": ["device", []],
  "error 404: search from the error page": ["error.html?code=404", [["fill", "[data-s]", "queue"], ["press", "Enter"]]],
  "error 403: ask for access": ["error.html?code=403", [["click", "[data-request]"]]],
  "error 500: try again": ["error.html?code=500", [["click", "[data-retry]"]]],
  // settings-runners is live on the API: its checks are the "runners (wired)" ones below.
};

const TYPES = { ".html": "text/html", ".css": "text/css", ".js": "text/javascript", ".svg": "image/svg+xml", ".woff2": "font/woff2", ".jpg": "image/jpeg", ".png": "image/png" };
const design = createServer(async (req, res) => {
  const path = join(ROOT, "design-source", decodeURIComponent(new URL(req.url, "http://x").pathname));
  try {
    res.writeHead(200, { "content-type": TYPES[extname(path)] ?? "application/octet-stream" }).end(await readFile(path));
  } catch {
    res.writeHead(404).end();
  }
}).listen(DESIGN_PORT);
const SITE_ORIGIN = `http://localhost:${SITE_PORT}`;
const stubApi = startStubApi(Number(process.env.STUB_PORT ?? 4052));
const server = spawn("bunx", ["next", process.env.DEV ? "dev" : "start", "-p", String(SITE_PORT)], { cwd: ROOT, stdio: "ignore", env: { ...process.env, LORX_API_ORIGIN: stubApi.origin } });
for (let i = 0; ; i++) {
  try {
    if ((await fetch(`http://localhost:${SITE_PORT}/dashboard`)).ok) break;
  } catch {}
  if (i > 120) throw new Error("server did not start");
  await new Promise((r) => setTimeout(r, 500));
}

const toUrl = (side, start) => {
  const m = start.match(/^([a-z-]+)(\.html)?(.*)$/);
  return side === "design" ? `http://localhost:${DESIGN_PORT}/site/${m[1]}.html${m[3]}` : `http://localhost:${SITE_PORT}${ROUTES[m[1]]}${m[3]}`;
};
const where = (url) => {
  const u = new URL(url);
  const key = u.pathname.startsWith("/site/") ? u.pathname.slice(6).replace(/\.html$/, "") : BY_ROUTE[u.pathname] ?? u.pathname;
  return key + u.search.replace(/[?&]theme=[^&]*/, "") + u.hash;
};

async function snapshot(page) {
  const state = await page.evaluate(() => {
    // one-time tokens come from crypto.getRandomValues, so mask them
    const t = (el) => (el?.innerText ?? "").replace(/\s+/g, " ").replace(/\b(lx[a-z]*_|req_)[0-9a-f]{8,}\b/g, "$1<random>").trim();
    return {
      main: t(document.querySelector("main")),
      toast: document.querySelector(".toast.show")?.textContent ?? "",
      dialogs: [...document.querySelectorAll("dialog[open]")].map((d) => `${d.id}: ${t(d)}`),
      drawers: [...document.querySelectorAll(".open, .drawer.open")].length,
      menus: [...document.querySelectorAll(".menu:not([hidden])")].map((m) => m.id),
      states: ["pressed", "selected", "checked", "expanded", "current"].map((a) => `${a}:${document.querySelectorAll(`[aria-${a}="true"],[aria-${a}="page"]`).length}`).join(" "),
      theme: document.documentElement.dataset.theme,
    };
  });
  return { page: where(page.url()), ...state };
}

async function run(side, start, steps, { realtime = false } = {}) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, permissions: ["clipboard-read", "clipboard-write"], reducedMotion: "reduce" });
  await ctx.addCookies([{ ...SESSION_COOKIE, url: SITE_ORIGIN }]);
  await ctx.addInitScript(() => localStorage.setItem("lorx-theme", "light"));
  const page = await ctx.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
  if (!realtime) await page.clock.install({ time: new Date("2026-09-23T10:00:00") });
  // Time is frozen, so advance it until the page stops changing: client navigation waits on timers.
  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      if (realtime) await page.waitForTimeout(400);
      else await page.clock.runFor(400);
      await page.waitForTimeout(60); // let real async work (clipboard writes, fetches) land
      await page.waitForLoadState("networkidle").catch(() => {});
      if (side === "port") await page.locator("#main[data-behaviors='ready']").waitFor({ state: "attached", timeout: 10000 }).catch(() => {});
    }
  };
  await page.goto(toUrl(side, start));
  await settle();
  const trail = [await snapshot(page)];
  for (const [action, sel, arg] of steps) {
    try {
      if (action === "click") await page.locator(sel).nth(typeof arg === "number" ? arg : 0).click(typeof arg === "object" ? arg : { timeout: 5000 });
      else if (action === "fill") await page.locator(sel).first().fill(arg);
      else if (action === "press") await page.keyboard.press(sel);
      else if (action === "tick") realtime ? await page.waitForTimeout(sel) : await page.clock.runFor(sel);
    } catch (e) {
      trail.push({ error: `${action} ${sel}: ${String(e.message).split("\n")[0]}` });
      break;
    }
    await settle();
    trail.push(await snapshot(page));
  }
  await ctx.close();
  return { trail, errors };
}

const browser = await chromium.launch({ chromiumSandbox: true });
let failures = 0;
const only = process.env.ONLY?.split(",");
// Screens on real data are checked end to end (scripts/e2e-repos.mjs), not against the design's sample.
const LIVE = liveScreens(ROOT);
for (const [name, [start, steps, opts]] of Object.entries(SCENARIOS)) {
  if (only && !only.some((o) => name.includes(o))) continue;
  if (LIVE.has(start.match(/^[a-z-]+/)[0])) {
    console.log(`skip ${name} (live on the API)`);
    continue;
  }
  const d = await run("design", start, steps, opts);
  const p = await run("port", start, steps, opts);
  // Values a wired page shows from the API compare as the design's examples (see wired-text.mjs).
  const pairs = wiredPairs(`app:${start.match(/^[a-z-]+/)[0]}`, SITE_ORIGIN);
  for (const s of p.trail) {
    if (s.main) s.main = toDesign(s.main, pairs);
    if (s.dialogs) s.dialogs = s.dialogs.map((t) => toDesign(t, pairs));
  }
  let bad = p.errors.length ? `port errors: ${p.errors.join(" | ").slice(0, 300)}` : "";
  for (let i = 0; !bad && i < Math.max(d.trail.length, p.trail.length); i++) {
    const a = JSON.stringify(d.trail[i]), b = JSON.stringify(p.trail[i]);
    if (a !== b) {
      const step = i === 0 ? "on load" : `after ${JSON.stringify(steps[i - 1])}`;
      const keys = Object.keys({ ...d.trail[i], ...p.trail[i] }).filter((k) => JSON.stringify(d.trail[i]?.[k]) !== JSON.stringify(p.trail[i]?.[k]));
      bad = `${step}: ${keys.map((k) => `${k}\n       design: ${JSON.stringify(d.trail[i]?.[k])?.slice(0, 220)}\n       port:   ${JSON.stringify(p.trail[i]?.[k])?.slice(0, 220)}`).join("\n     ")}`;
    }
  }
  if (!bad && d.trail.some((s) => s.error)) bad = `scenario broken in the design itself: ${d.trail.find((s) => s.error).error}`;
  console.log(`${bad ? "FAIL" : "PASS"} ${name} (${steps.length} steps)${bad ? `\n     ${bad}` : ""}`);
  if (bad) failures++;
}
// Wired pages: behaviour against the API rather than against the design's prototype script.
// The stand-in answers with the real server's statuses and messages (see stub-api.mjs).
async function wired(name, fn, { cookie = SESSION_COOKIE.value, headers } = {}) {
  if (only && !only.some((o) => name.includes(o))) return;
  stubApi.reset();
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, reducedMotion: "reduce", extraHTTPHeaders: headers });
  await ctx.addCookies([{ ...SESSION_COOKIE, value: cookie, url: SITE_ORIGIN }]);
  const page = await ctx.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  // the API's own 4xx answers are logged by the browser as failed loads; those are the point here
  page.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
  let bad = "";
  try {
    await fn(page);
    if (errors.length) bad = `page errors: ${errors.join(" | ").slice(0, 300)}`;
  } catch (e) {
    bad = String(e.message ?? e).split("\n")[0];
  }
  await ctx.close();
  console.log(`${bad ? "FAIL" : "PASS"} ${name}${bad ? `\n     ${bad}` : ""}`);
  if (bad) failures++;
}
const is = (a, b, what) => {
  if (a !== b) throw new Error(`${what}: expected ${JSON.stringify(b)}, got ${JSON.stringify(a)}`);
};
const openDevice = async (page, query = "") => {
  await page.goto(`${SITE_ORIGIN}/device${query}`);
  await page.locator("[data-code]").waitFor({ timeout: 10000 });
};
const card = (page) => page.locator("[data-card]").innerText();
const toast = (page) => page.locator(".toast.show").textContent({ timeout: 5000 });

await wired("device (wired): the terminal hint shows this site", async (page) => {
  await openDevice(page);
  const text = await card(page);
  if (!text.includes(`${SITE_ORIGIN}/device and enter`)) throw new Error(`hint: ${text}`);
});
await wired("device (wired): short and unknown codes are refused", async (page) => {
  await openDevice(page);
  await page.fill("[data-code]", "WDJB");
  await page.click("[data-cf] button");
  is(await page.locator("#code-err").innerText(), "The code has 8 letters.", "short code");
  is(stubApi.calls.some((c) => c.startsWith("GET /device/")), false, "a short code reached the API");
  await page.fill("[data-code]", "bcdfghjk");
  is(await page.inputValue("[data-code]"), "BCDF-GHJK", "typed code is formatted");
  await page.click("[data-cf] button");
  await page.locator("#code-err").waitFor();
  is(await page.locator("#code-err").innerText(), "That code doesn’t match a waiting device. Check the terminal and try again.", "unknown code");
  is(await page.getAttribute("[data-code]", "aria-invalid"), "true", "field marked invalid");
});
await wired("device (wired): an expired code says so", async (page) => {
  await openDevice(page);
  await page.fill("[data-code]", STUB_EXPIRED_CODE);
  await page.click("[data-cf] button");
  await page.getByText("That code has expired").waitFor({ timeout: 5000 });
  await page.click("[data-again]");
  await page.locator("[data-code]").waitFor();
});
await wired("device (wired): ?code= pre-fills, confirm shows the real request", async (page) => {
  await openDevice(page, `?code=${STUB_DEVICE_CODE.toLowerCase()}`);
  is(await page.inputValue("[data-code]"), STUB_DEVICE_CODE, "pre-filled code");
  await page.click("[data-cf] button");
  await page.locator("[data-allow]").waitFor({ timeout: 5000 });
  const text = await card(page);
  for (const want of ["Allow this device?", "bit will act as hallelx2", "bit 0.3.1 on hallelx2-mbp", "macOS 15 · arm64 · 102.89.0.1 · asked 12 seconds ago", "SHA256:Qx3bT0wYl3mM1b6pD2bH0zC9n1rXv0y8s4VQ1f2kL7o"]) {
    if (!text.includes(want)) throw new Error(`confirm step is missing "${want}": ${text.slice(0, 300)}`);
  }
  if (text.includes("different network")) throw new Error("same-address request shows the different-network warning");
});
await wired("device (wired): allow asks for the password, then signs the device in", async (page) => {
  await openDevice(page, `?code=${STUB_DEVICE_CODE}`);
  await page.click("[data-cf] button");
  await page.click("[data-allow]");
  await page.locator("#su-pw").waitFor({ state: "visible", timeout: 5000 });
  is(await page.locator("[data-allow]").innerText(), "Confirm and allow", "button after step-up is required");
  await page.fill("#su-pw", "not the password");
  await page.click("[data-allow]");
  is(await toast(page), "That password isn't right.", "wrong password");
  await page.fill("#su-pw", STUB_PASSWORD);
  await page.click("[data-allow]");
  await page.getByText("bit is signed in").waitFor({ timeout: 5000 });
  is(await toast(page), "bit 0.3.1 on hallelx2-mbp can now use bit as you.", "done toast");
  const text = await card(page);
  if (!text.includes(`Signed in as hallelx2 on ${new URL(SITE_ORIGIN).host}`)) throw new Error(`done step: ${text}`);
  if (!text.includes("Added hallelx2-mbp's key for signing")) throw new Error(`done step lacks the key line: ${text}`);
  const approve = stubApi.calls.filter((c) => c === `POST /device/${STUB_DEVICE_CODE}/approve`).length;
  is(approve, 2, "approve attempts (one refused for step-up, one allowed)");
  is(stubApi.bodies[`POST /device/${STUB_DEVICE_CODE}/approve`]?.add_ssh_key, true, "key added by default");
});
await wired("device (wired): the capabilities are the server's, and the key is a choice", async (page) => {
  await openDevice(page, `?code=${STUB_DEVICE_CODE}`);
  await page.click("[data-cf] button");
  await page.locator("[data-allow]").waitFor({ timeout: 5000 });
  const text = await card(page);
  for (const want of ["Clone and push to repositories you can write to", "Open and update change requests, and run bit review", "Run ci on hosted runners and read job logs", "It can't change settings, secrets or who has access."]) {
    if (!text.includes(want)) throw new Error(`missing "${want}": ${text.slice(0, 400)}`);
  }
  await page.uncheck("[data-add-key]");
  await page.click("[data-allow]");
  await page.fill("#su-pw", STUB_PASSWORD);
  await page.click("[data-allow]");
  await page.getByText("bit is signed in").waitFor({ timeout: 5000 });
  is(stubApi.bodies[`POST /device/${STUB_DEVICE_CODE}/approve`]?.add_ssh_key, false, "key left out when unticked");
  if ((await card(page)).includes("key for signing")) throw new Error("done step claims a key was added");
});
await wired("device (wired): a GitHub-only account confirms with GitHub and comes back approved", async (page) => {
  stubApi.set({ passwordless: true });
  await openDevice(page, `?code=${STUB_DEVICE_CODE}`);
  await page.click("[data-cf] button");
  await page.click("[data-allow]");
  await page.locator("#su-pw").waitFor({ state: "visible", timeout: 5000 });
  await page.fill("#su-pw", "anything");
  await page.click("[data-allow]");
  is(await toast(page), "Your account signs in with GitHub. Confirm it's you there, then allow the device.", "no-password toast");
  is(await page.locator("[data-allow]").innerText(), "Confirm with GitHub", "button switches to GitHub");
  is(await page.locator("#su-pw").isVisible(), false, "password box hidden");
  await page.click("[data-allow]");
  await page.getByText("bit is signed in").waitFor({ timeout: 10000 });
  const u = new URL(page.url());
  is(u.pathname + u.search, `/device?code=${STUB_DEVICE_CODE}`, "step_up removed from the address bar");
  if (!stubApi.calls.some((c) => c.startsWith("GET /auth/github/start"))) throw new Error("never went to GitHub");
});
await wired("device (wired): a refused CSRF token is fetched again and the call retried", async (page) => {
  await openDevice(page, `?code=${STUB_DEVICE_CODE}`);
  await page.click("[data-cf] button");
  // The first unsafe call caches the token (and is refused for step-up).
  await page.click("[data-allow]");
  await page.locator("#su-pw").waitFor({ state: "visible", timeout: 5000 });
  stubApi.set({ csrf: "rotated" }); // e.g. the cookie was cleared in another tab
  await page.fill("#su-pw", STUB_PASSWORD);
  await page.click("[data-allow]");
  await page.getByText("bit is signed in").waitFor({ timeout: 5000 });
  is(stubApi.calls.filter((c) => c === "POST /auth/step-up").length, 2, "step-up attempts (refused for CSRF, then retried)");
  is(stubApi.calls.filter((c) => c === "GET /auth/csrf").length, 2, "token fetches");
});
await wired("device (wired): a failed deny says so and keeps the request open", async (page) => {
  await openDevice(page, `?code=${STUB_DEVICE_CODE}`);
  await page.click("[data-cf] button");
  await page.locator("[data-deny]").waitFor({ timeout: 5000 });
  await page.route("**/api/v1/device/*/deny", (r) => r.abort());
  await page.click("[data-deny]");
  const t = await toast(page);
  if (!t.startsWith("Couldn't deny it")) throw new Error(`toast: ${t}`);
  is(await page.locator("[data-deny]").isEnabled(), true, "deny can be tried again");
  if ((await card(page)).includes("Denied")) throw new Error("claimed denied");
});
await wired("gate: an ended session goes to sign-in and keeps the query", async (page) => {
  await page.goto(`${SITE_ORIGIN}/device?code=${STUB_DEVICE_CODE}`);
  const u = new URL(page.url());
  is(u.pathname, "/register", "sent to sign in");
  is(u.searchParams.get("return"), `/device?code=${STUB_DEVICE_CODE}`, "return keeps the query");
}, { cookie: REVOKED_SESSION });
await wired("gate: a client's own return header is ignored", async (page) => {
  await page.goto(`${SITE_ORIGIN}/device`);
  is(new URL(page.url()).searchParams.get("return"), "/device", "return");
}, { cookie: REVOKED_SESSION, headers: { "x-lorx-return": "/dashboard?evil" } });
await wired("app bar: the account menu names the signed-in account", async (page) => {
  await page.goto(`${SITE_ORIGIN}/dashboard`);
  is(await page.locator("#m-me .menu-h").textContent(), "Signed in as hallelx2", "menu header");
});
await wired("app bar: sign-out waits for the server", async (page) => {
  stubApi.set({ signoutFails: true });
  await page.goto(`${SITE_ORIGIN}/dashboard`);
  await page.locator("#main[data-behaviors='ready']").waitFor({ state: "attached", timeout: 10000 });
  await page.click("[data-dd='m-me']");
  await page.getByRole("link", { name: "Sign out" }).click();
  const t = await toast(page);
  if (!t.startsWith("Couldn't sign you out")) throw new Error(`toast: ${t}`);
  is(new URL(page.url()).pathname, "/dashboard", "stayed");
  stubApi.set({ signoutFails: false });
  await page.getByRole("link", { name: "Sign out" }).click({ force: true });
  await page.waitForURL((u) => u.pathname !== "/dashboard", { timeout: 5000 });
  is(stubApi.calls.filter((c) => c === "POST /auth/signout").length, 2, "sign-out calls");
});
await wired("device (wired): deny stops the code", async (page) => {
  await openDevice(page, `?code=${STUB_DEVICE_CODE}`);
  await page.click("[data-cf] button");
  await page.click("[data-deny]");
  await page.getByText("Denied").waitFor({ timeout: 5000 });
  is(stubApi.calls.includes(`POST /device/${STUB_DEVICE_CODE}/deny`), true, "deny reached the API");
  await page.click("[data-again]");
  await page.fill("[data-code]", STUB_DEVICE_CODE);
  await page.click("[data-cf] button");
  await page.locator("#code-err").waitFor();
  is(await page.locator("#code-err").innerText(), "That code doesn’t match a waiting device. Check the terminal and try again.", "a denied code is spent");
});

// Settings → Account on the API (the stand-in starts from the design's tokens and keys).
const openAccount = async (page, hash = "") => {
  await page.goto(`${SITE_ORIGIN}/settings/account${hash}`);
  await page.locator('#main[data-behaviors="ready"]').waitFor({ timeout: 10000 });
};
const confirmPassword = async (page, password = STUB_PASSWORD) => {
  await page.locator("#su-pw").waitFor({ timeout: 5000 });
  await page.locator("#su-pw").fill(password);
  await page.getByRole("button", { name: "Confirm", exact: true }).click();
};
const openRunners = async (page) => {
  await page.goto(`${SITE_ORIGIN}/settings/runners`);
  await page.locator("[data-runners]").waitFor({ timeout: 10000 });
};
const confirmStepUp = async (page, password = STUB_PASSWORD) => {
  await page.locator("#stepup-pw").waitFor({ timeout: 5000 });
  await page.locator("#stepup-pw").fill(password);
  await page.locator("#stepup-pw").press("Enter");
};
await wired("runners (wired): the account's runners, their states and the routing they make", async (page) => {
  await openRunners(page);
  is(await page.locator("[data-runners] tr").count(), 3, "runners from the API");
  is(await page.locator('[data-runner="laptop"] [data-state]').innerText(), "Running a job", "busy");
  is((await page.locator('[data-runner="gpu-box"] [data-state]').innerText()).startsWith("Offline, last seen"), true, "offline says when it was seen");
  is(await page.locator('[data-runner="mac-mini"] [data-state]').innerText(), "Draining", "draining");
  const routing = await page.locator('[data-od-id="routing"]').innerText();
  is(routing.includes("runner: gpu"), true, "a label routes");
  is(routing.includes("gpu-box · offline, jobs will wait"), true, "an offline-only label says jobs wait");
  is(routing.includes("runner: linux"), false, "os and arch labels are not routes");
  is((await page.content()).includes("Hosted pool"), false, "no made-up hosted pool");
});
await wired("runners (wired): register asks for the password, shows the command, and sees the runner connect", async (page) => {
  await openRunners(page);
  await page.locator("[data-reg-open]").click();
  await confirmStepUp(page);
  await page.locator("#reg[open]").waitFor({ timeout: 5000 });
  is((await page.locator('[data-c="2"]').innerText()).includes("bit runner register") && (await page.locator('[data-c="2"]').innerText()).includes("lorx_rr_stubtoken"), true, "the register command carries the token");
  is(await page.locator('[data-c="3"]').innerText(), "bit runner run", "start command");
  await page.locator('[data-o="windows"]').click();
  is(await page.locator('[data-c="1"]').innerText(), "irm https://bit.lorx.space/install.ps1 | iex", "Windows installs with PowerShell");
  is(await page.locator("[data-wait-t]").innerText(), "Waiting for the runner to connect…", "waiting");
  stubApi.addRunner({ name: "new-box", labels: ["linux", "x64"] });
  await page.locator("[data-wait].ok").waitFor({ timeout: 10000 });
  is((await page.locator("[data-wait-t]").innerText()).startsWith("Connected: new-box"), true, "connected");
  await page.locator("#reg").getByRole("button", { name: "Done" }).click();
  is((await page.content()).includes("lorx_rr_stubtoken"), false, "the token is gone with the dialog");
  is(await page.locator('[data-runner="new-box"]').count(), 1, "the new runner is listed");
});
await wired("runners (wired): drain, resume and remove", async (page) => {
  await openRunners(page);
  await page.locator('[data-runner="laptop"] [data-dd]').click();
  await page.locator('[data-drain="laptop"]').click();
  is(await toast(page), "laptop will finish its job and take no more.", "drain toast");
  is(stubApi.bodies["POST /user/runners/rn_stub_1/drain"]?.draining, true, "drain sent");
  is(await page.locator('[data-runner="laptop"] [data-state]').innerText(), "Draining: finishing its job", "draining with its job");
  await page.locator('[data-runner="mac-mini"] [data-dd]').click();
  await page.locator('[data-drain="mac-mini"]').click();
  await page.locator('[data-runner="mac-mini"] [data-state="idle"]').waitFor({ timeout: 5000 });
  is(stubApi.bodies["POST /user/runners/rn_stub_3/drain"]?.draining, false, "resume sent");
  await page.locator('[data-runner="gpu-box"] [data-dd]').click();
  await page.locator('[data-rm="gpu-box"]').click();
  await page.getByRole("button", { name: "Remove runner" }).click();
  await page.locator('[data-runner="gpu-box"]').waitFor({ state: "detached", timeout: 5000 });
  is(stubApi.calls.includes("DELETE /user/runners/rn_stub_2"), true, "remove sent");
});
await wired("account (wired): sections follow the hash, and show the API's account", async (page) => {
  await openAccount(page, "#tokens");
  is(await page.locator("section#tokens").isHidden(), false, "#tokens shown");
  is(await page.locator("section#profile").isHidden(), true, "#profile hidden");
  await page.locator('[data-p="keys"]').click();
  is(new URL(page.url()).hash, "#keys", "hash follows the nav");
  is(await page.locator('[data-p="keys"]').getAttribute("aria-current"), "page", "nav marks the section");
  is(await page.locator("#pf-u").inputValue(), "hallelx2", "username from /me");
  is(await page.locator("[data-keys] .krow").count(), 3, "keys from the API");
  is(await page.locator("[data-tokens] .krow").count(), 3, "tokens from the API");
  is((await page.locator('[data-token="old deploy hook"]').innerText()).includes("expired 3 days ago"), true, "an expired token says so");
  is(await page.locator('[data-token="old deploy hook"] [data-revoke]').innerText(), "Delete", "a dead token is deleted, not revoked");
});
await wired("account (wired): a new token asks for the password, shows its secret once, then only its display", async (page) => {
  await openAccount(page, "#tokens");
  await page.locator("[data-add-token]").click();
  await page.locator("#tok").getByRole("button", { name: "Create token" }).click();
  is(await page.locator("#tok .err-t").first().innerText(), "Give it a name you'll recognise.", "a name is needed");
  await page.locator("#tk-n").fill("ci bot");
  await page.locator("#tok").getByRole("button", { name: "Create token" }).click();
  await confirmPassword(page, "wrong");
  is(await page.locator("#su-err").innerText(), "That password isn't right.", "wrong password in place");
  await confirmPassword(page);
  const secret = await page.locator("[data-secret]").innerText({ timeout: 5000 });
  is(/^lorx_pat_stub/.test(secret), true, "secret shown");
  is(stubApi.bodies["POST /user/tokens"]?.repo_scope?.repo, "hallelx2/lorx", "scoped to the repository picked");
  is(stubApi.bodies["POST /user/tokens"]?.permissions?.runs, "write", "the design's default permissions");
  await page.locator("[data-tf-done]").click();
  is((await page.content()).includes(secret), false, "secret gone after Done");
  is(await page.locator('[data-token="ci bot"] code').first().innerText(), `lorx_pat_…${secret.slice(-4)}`, "only the display is listed");
});
await wired("account (wired): closing the password dialog creates nothing", async (page) => {
  await openAccount(page, "#tokens");
  await page.locator("[data-add-token]").click();
  await page.locator("#tk-n").fill("never");
  await page.locator("#tok").getByRole("button", { name: "Create token" }).click();
  await page.locator("#su-pw").waitFor();
  await page.keyboard.press("Escape");
  await page.waitForTimeout(300);
  is(stubApi.calls.filter((c) => c === "POST /user/tokens").length, 1, "one refused attempt, no retry");
  is(await page.locator('[data-token="never"]').count(), 0, "no token");
});
await wired("account (wired): renew reuses the confirmation, revoke asks first", async (page) => {
  await openAccount(page, "#tokens");
  await page.locator('[data-token="release script"] [data-renew]').click();
  await confirmPassword(page);
  is(/^Renewed release script until /.test(await toast(page)), true, "renewed");
  await page.locator('[data-token="grafana panel"] [data-renew]').click();
  await toast(page);
  is(stubApi.calls.filter((c) => c === "POST /auth/step-up").length, 1, "one password for both renewals");
  await page.locator('[data-token="grafana panel"] [data-revoke]').click();
  await page.getByRole("button", { name: "Cancel" }).last().click();
  is(stubApi.calls.some((c) => c.startsWith("DELETE /user/tokens/")), false, "cancel revokes nothing");
  await page.locator('[data-token="grafana panel"] [data-revoke]').click();
  await page.getByRole("button", { name: "Revoke token" }).click();
  await page.locator('[data-token="grafana panel"] [data-revoke]:text("Delete")').waitFor({ timeout: 5000 });
  is((await page.locator('[data-token="grafana panel"]').innerText()).includes("revoked"), true, "listed as revoked");
});
await wired("account (wired): a private key never leaves the browser; the server's refusals show in place", async (page) => {
  await openAccount(page, "#keys");
  await page.locator("[data-add-key]").click();
  await page.locator("#k-v").fill("-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----");
  await page.locator("#key").getByRole("button", { name: "Add key" }).click();
  is((await page.locator("#k-err").innerText()).startsWith("That is a private key."), true, "warning");
  is(stubApi.calls.includes("POST /user/keys"), false, "never sent");
  await page.locator("#k-v").fill("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMbpKey1");
  await page.locator("#key").getByRole("button", { name: "Add key" }).click();
  await confirmPassword(page);
  is(await page.locator("#k-err").innerText({ timeout: 5000 }), "You already added this key, as “MacBook Pro”. Change what it is for there.", "key_exists in place");
  await page.locator("#k-v").fill("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAINewKey99 me@laptop");
  await page.locator('#key [data-v="signing"]').click();
  await page.locator("#key").getByRole("button", { name: "Add key" }).click();
  await page.locator('[data-key="me@laptop"]').waitFor({ timeout: 5000 });
  is(stubApi.bodies["POST /user/keys"]?.usage, "signing", "usage sent");
  is((await page.locator('[data-key="me@laptop"]').innerText()).includes("Signing only"), true, "listed with its usage");
});
await wired("account (wired): edit and remove a key", async (page) => {
  await openAccount(page, "#keys");
  await page.locator('[data-key="Old desktop"] [data-edit-key]').click();
  await page.locator("#ke-n").fill("Attic desktop");
  await page.locator('#key-edit [data-v="signing"]').click();
  await page.locator("#key-edit").getByRole("button", { name: "Save" }).click();
  await page.locator('[data-key="Attic desktop"]').waitFor({ timeout: 5000 });
  is(stubApi.bodies[`PATCH /user/keys/01JKEY0000000000000000OLD3`]?.usage, "signing", "usage changed");
  is(stubApi.calls.includes("POST /auth/step-up"), false, "narrowing a key needs no step-up");
  await page.locator('[data-key="Attic desktop"] [data-rm-key]').click();
  await page.getByRole("button", { name: "Remove key" }).click();
  is(await toast(page), "Removed Attic desktop. It can no longer push or sign.", "removed");
  is(await page.locator("[data-keys] .krow").count(), 2, "gone from the list");
});
await wired("account (wired): the security log names what happened", async (page) => {
  await openAccount(page, "#security");
  const log = await page.locator("[data-security-log]").innerText();
  for (const want of ["Signed in", "Created the token release script", "A sign-in failed", "Firefox on Linux"]) is(log.includes(want), true, `log shows ${want}`);
  is(await page.locator("[data-unavailable]").count() > 0, true, "unbuilt parts say so");
});

await browser.close();
server.kill(); stubApi.close();
design.close();
console.log(failures ? `\n${failures} failing` : "\nAll app scenarios match the design");
process.exit(failures ? 1 : 0);
