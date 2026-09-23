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
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { readFileSync } from "node:fs";
import { join, extname } from "node:path";

const ROOT = new URL("..", import.meta.url).pathname;
const DESIGN_PORT = 4049, SITE_PORT = 4051;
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
  "shell: palette search and jump": ["dashboard", [["press", "Control+k"], ["fill", "#pq", "issues"], ["press", "ArrowDown"], ["press", "Enter"]], { realtime: true }],
  "shell: keyboard g i": ["dashboard", [["press", "g"], ["press", "i"]]],
  "shell: c on /issues opens New issue": ["issues", [["press", "c"]], { realtime: true }],
  "shell: palette search everything from /search": ["search.html?q=lease", [["press", "Control+k"], ["fill", "#pq", "queue"], ["press", "End"], ["press", "Enter"]], { realtime: true }],
  "shell: shortcuts and new repo validation": ["dashboard", [["press", "?"], ["press", "Escape"], ["click", '[data-dd="m-new"]'], ["click", '[data-modal="new-repo"]'], ["fill", "#nr-n", "bad name!"], ["click", '#new-repo button[value="ok"]']]],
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
  "settings-account: tokens tab, new token, revoke": ["settings-account.html#tokens", [["click", "[data-add-token]"], ["press", "Escape"], ["click", "[data-revoke]"]]],
  "settings-account: sections": ["settings-account", [["click", "[data-p]", 1], ["click", "[data-p]", 3], ["click", "[data-add-key]"]]],
  "settings-org: members, invite, sso": ["settings-org.html#members", [["click", "[data-invite]"], ["press", "Escape"], ["click", "[data-p]", 2]]],
  "settings-org: audit log": ["settings-org.html#audit", []],
  "device: code flow": ["device", []],
  "error 404: search from the error page": ["error.html?code=404", [["fill", "[data-s]", "queue"], ["press", "Enter"]]],
  "error 403: ask for access": ["error.html?code=403", [["click", "[data-request]"]]],
  "error 500: try again": ["error.html?code=500", [["click", "[data-retry]"]]],
  "settings-runners: drain and register": ["settings-runners", [["click", '[data-dd^="rn-"]'], ["click", "[data-drain]"], ["click", "[data-reg-open]"]]],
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
const server = spawn("bunx", ["next", process.env.DEV ? "dev" : "start", "-p", String(SITE_PORT)], { cwd: ROOT, stdio: "ignore" });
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

const browser = await chromium.launch();
let failures = 0;
const only = process.env.ONLY?.split(",");
for (const [name, [start, steps, opts]] of Object.entries(SCENARIOS)) {
  if (only && !only.some((o) => name.includes(o))) continue;
  const d = await run("design", start, steps, opts);
  const p = await run("port", start, steps, opts);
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
await browser.close();
server.kill();
design.close();
console.log(failures ? `\n${failures} failing` : "\nAll app scenarios match the design");
process.exit(failures ? 1 : 0);
