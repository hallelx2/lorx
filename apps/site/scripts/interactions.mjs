// Behaviour check: every interaction in the handoff works in the port.
//
//   bun run build && bun run test:interactions          # against `next start`
//   DEV=1 bun run test:interactions                     # against `next dev` (catches double wiring)
import { chromium } from "playwright";
import { spawn } from "node:child_process";
import { startStubApi, SESSION_COOKIE, STUB_PASSWORD } from "./stub-api.mjs";

const ROOT = new URL("..", import.meta.url).pathname;
const PORT = 4046;
const BASE = `http://localhost:${PORT}`;
const SITE_ORIGIN = `http://localhost:${PORT}`;
const stubApi = startStubApi(4053);
const server = spawn("bunx", ["next", process.env.DEV ? "dev" : "start", "-p", String(PORT)], { cwd: ROOT, stdio: "ignore", env: { ...process.env, LORX_API_ORIGIN: stubApi.origin } });
for (let i = 0; ; i++) {
  try {
    if ((await fetch(BASE)).ok) break;
  } catch {}
  if (i > 120) throw new Error("server did not start");
  await new Promise((r) => setTimeout(r, 500));
}

const browser = await chromium.launch({ chromiumSandbox: true });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, permissions: ["clipboard-read", "clipboard-write"] });
  await ctx.addCookies([{ ...SESSION_COOKIE, url: SITE_ORIGIN }]);
let failures = 0;
const errors = [];

async function check(name, fn) {
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${name}: ${e}`));
  // an intentional 404 makes the browser log the document's own status; that one is expected
  // and a check that expects the API to refuse something sees the browser log that response
  page.on("console", (m) => m.type() === "error" && !(name.includes("404") && /status of 404/.test(m.text())) && !(/refused/.test(name) && /status of 401/.test(m.text())) && !(/reset link \(expired\)/.test(name) && /status of 400/.test(m.text())) && !(/choose a new password/.test(name) && /status of 422/.test(m.text())) && errors.push(`${name}: ${m.text()}`));
  try {
    await fn(page);
    console.log(`PASS ${name}`);
  } catch (e) {
    failures++;
    console.log(`FAIL ${name}\n     ${String(e.message ?? e).split("\n")[0]}`);
  } finally {
    await page.close();
  }
}
const expectEq = (a, b, what) => {
  if (a !== b) throw new Error(`${what}: expected ${JSON.stringify(b)}, got ${JSON.stringify(a)}`);
};
// Behaviours wire up after hydration; wait for them like a user's first interaction would.
const ready = (page) => page.locator("#main[data-behaviors='ready']").waitFor({ state: "attached", timeout: 10000 });
const toastText = (page) => page.locator(".toast.show").textContent({ timeout: 3000 });

await check("theme toggle switches and persists", async (page) => {
  await page.goto(`${BASE}/?theme=light`);
  await ready(page);
  await page.click("[data-theme-toggle]");
  expectEq(await page.evaluate(() => document.documentElement.dataset.theme), "dark", "theme after click");
  await page.goto(`${BASE}/pricing`);
  await ready(page);
  expectEq(await page.evaluate(() => document.documentElement.dataset.theme), "dark", "theme after reload");
  await page.evaluate(() => localStorage.removeItem("lorx-theme"));
});

await check("mobile menu opens and closes", async (page) => {
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto(BASE);
  await ready(page);
  await page.click(".menu-btn");
  expectEq(await page.locator(".nav").evaluate((n) => n.classList.contains("menu-open")), true, "menu open");
  await page.click(".menu-btn");
  expectEq(await page.locator(".nav").evaluate((n) => n.classList.contains("menu-open")), false, "menu closed");
});

await check("home: bit command tabs play the terminal", async (page) => {
  await page.goto(BASE);
  await ready(page);
  const tabs = page.locator(".bit-cmds button");
  await tabs.nth(1).scrollIntoViewIfNeeded();
  await tabs.nth(1).click();
  expectEq(await tabs.nth(1).getAttribute("aria-selected"), "true", "selected tab");
  await page.locator("#try-term .tb-cmd", { hasText: "bit run" }).waitFor({ timeout: 5000 });
});

await check("home: feature cards in a row are the same height, with no gaps", async (page) => {
  for (const width of [1440, 1280, 1100, 800]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto(BASE);
    await ready(page);
    const rows = await page.evaluate(() => {
      const by = {};
      for (const e of document.querySelectorAll(".bento > .feature")) {
        const r = e.getBoundingClientRect();
        (by[Math.round(r.top)] ??= []).push({ h: Math.round(r.height), w: Math.round(r.width) });
      }
      return Object.values(by);
    });
    const grid = await page.evaluate(() => document.querySelector(".bento").getBoundingClientRect().width);
    for (const row of rows) {
      if (new Set(row.map((c) => c.h)).size !== 1) throw new Error(`@${width}: heights ${row.map((c) => c.h)}`);
      const used = row.reduce((a, c) => a + c.w, 0);
      if (used < grid * 0.85) throw new Error(`@${width}: a row fills ${used} of ${Math.round(grid)}px`);
    }
  }
});

await check("home: copy install command shows a toast", async (page) => {
  await page.goto(BASE);
  await ready(page);
  await page.locator("[data-copy-install]").first().click();
  expectEq(await toastText(page), "Install command copied. Paste it into your terminal.", "toast");
});

await check("pricing: FAQ accordion opens one item at a time", async (page) => {
  await page.goto(`${BASE}/pricing`);
  await ready(page);
  const items = page.locator("[data-accordion] > *");
  if ((await items.count()) < 2) throw new Error("no accordion items");
  await items.nth(1).locator("button").click();
  expectEq(await items.nth(1).evaluate((i) => i.classList.contains("open")), true, "second open");
  expectEq(await page.locator("[data-accordion] > .open").count(), 1, "open count");
});

await check("product: tabs, approve and toasts", async (page) => {
  await page.goto(`${BASE}/product`);
  await ready(page);
  const tab = page.locator('[role="tab"][aria-controls="panel-teams"]');
  await tab.click();
  expectEq(await page.locator("#panel-teams").isHidden(), false, "collaborate panel visible");
  expectEq(await page.locator("#panel-you").isHidden(), true, "build panel hidden");
  await page.locator("[data-onclick='approve']").first().click();
  await page.locator(".approve[data-state='approved']").first().waitFor({ timeout: 2000 });
});

await check("docs: search finds pages, a page has its sections, contents and copy, / focuses search", async (page) => {
  await page.goto(`${BASE}/docs`);
  await ready(page);
  expectEq(await page.locator(".cats .cat").count(), 6, "topic cards");
  await page.fill("#q", "mirror");
  const hits = await page.locator("[data-results] .article b").allInnerTexts();
  if (!hits.includes("Move from GitHub")) throw new Error(`search "mirror" found ${JSON.stringify(hits)}`);
  await page.fill("#q", "zzzqqq");
  expectEq(await page.locator("[data-none]").isVisible(), true, "nothing-matches message");
  await page.fill("#q", "workflow");
  await page.locator("[data-results] .article", { hasText: "Workflow files" }).click();
  await page.waitForURL(`${BASE}/docs/ci/workflows`);
  expectEq(await page.locator(".docs-side [aria-current=page]").first().innerText(), "Workflow files", "current page in the sidebar");
  if ((await page.locator(".docs-toc a").count()) < 3) throw new Error("no contents");
  if ((await page.locator(".doc-code .copy").count()) < 1) throw new Error("no copy buttons");
  expectEq(await page.locator(".doc-pager .next b").innerText(), "Run CI on your machine", "next page");
  await page.goto(`${BASE}/docs`);
  await ready(page);
  await page.locator("body").click({ position: { x: 5, y: 400 } });
  await page.keyboard.press("/");
  expectEq(await page.evaluate(() => document.activeElement?.id), "q", "focused search");
  for (const [url, type] of [["/docs/ci/workflows.md", "text/markdown"], ["/llms.txt", "text/plain"], ["/skills/lorx/SKILL.md", "text/plain"]]) {
    const res = await page.request.get(`${BASE}${url}`);
    expectEq(res.status(), 200, url);
    if (!res.headers()["content-type"].startsWith(type)) throw new Error(`${url}: ${res.headers()["content-type"]}`);
  }
});

await check("register: validation, stepper and deep links", async (page) => {
  await page.goto(`${BASE}/register`);
  await ready(page);
  const step1 = page.locator("[data-step='1']");
  await step1.locator("[type=submit]").click();
  if ((await page.locator("[data-step='1'] [aria-invalid='true']").count()) === 0) throw new Error("empty submit was not flagged");
  await page.fill("#r-pw", "Tr0ub4dor&3xyz");
  if (!(Number(await page.locator(".strength").getAttribute("data-s")) >= 3)) throw new Error("strength meter did not rise");
  await page.goto(`${BASE}/register#signin`);
  await ready(page);
  expectEq(await page.locator("#signin-form").isVisible(), true, "sign-in form from #signin");
  await page.locator("#signin-form [type=submit]").click();
  if ((await page.locator("#signin-form [aria-invalid='true']").count()) === 0) throw new Error("sign-in empty submit not flagged");
});

await check("register: a wrong password is refused in place", async (page) => {
  await page.goto(`${BASE}/register#signin`);
  await ready(page);
  await page.fill("#s-email", "hallelx2@lorx.dev");
  await page.fill("#s-pw", "not the password");
  await page.locator("#signin-form [type=submit]").click();
  await page.locator("[data-banner='signin']").filter({ hasText: "isn't right" }).waitFor({ timeout: 5000 });
  expectEq(await page.locator("[data-banner='signin']").textContent(), "That username or password isn't right.", "banner");
  expectEq(new URL(page.url()).pathname, "/register", "stays on sign-in");
  expectEq(await page.locator("#signin-form [type=submit]").isDisabled(), false, "form usable again");
});

await check("register: signing in opens the dashboard", async (page) => {
  await page.goto(`${BASE}/register#signin`);
  await ready(page);
  await page.fill("#s-email", "hallelx2@lorx.dev");
  await page.fill("#s-pw", STUB_PASSWORD);
  await page.locator("#signin-form [type=submit]").click();
  await page.waitForURL(`${BASE}/dashboard`, { timeout: 5000 });
  await page.locator("#main[data-behaviors='ready']").waitFor({ state: "attached", timeout: 10000 });
  expectEq(await page.evaluate(() => document.body.classList.contains("app")), true, "app shell after sign-in");
});

await check("register: signing in goes back to ?return", async (page) => {
  await page.goto(`${BASE}/register?return=${encodeURIComponent("/inbox?filter=mine")}#signin`);
  await ready(page);
  await page.fill("#s-email", "hallelx2@lorx.dev");
  await page.fill("#s-pw", STUB_PASSWORD);
  await page.locator("#signin-form [type=submit]").click();
  await page.waitForURL(`${BASE}/inbox?filter=mine`, { timeout: 5000 });
});

for (const evil of ["//evil.example/steal", "/.//evil.example/steal", "/a/..//evil.example/steal", "/\t/evil.example/steal", "/\\evil.example/steal", "https://evil.example/steal"]) {
  await check(`register: ?return=${JSON.stringify(evil)} never leaves the site`, async (page) => {
    await page.goto(`${BASE}/register?return=${encodeURIComponent(evil)}#signin`);
    await ready(page);
    await page.fill("#s-email", "hallelx2@lorx.dev");
    await page.fill("#s-pw", STUB_PASSWORD);
    await page.locator("#signin-form [type=submit]").click();
    await page.waitForURL(`${BASE}/dashboard`, { timeout: 5000 });
  });
}

await check("reset link: choose a new password, then sign in", async (page) => {
  await page.goto(`${BASE}/reset-password#token=stub-good`);
  await page.waitForURL((u) => u.pathname === "/sign-in", { timeout: 5000 });
  await ready(page);
  await page.locator("#np-pw").waitFor({ timeout: 5000 });
  expectEq(new URL(page.url()).hash.includes("reset"), false, "token left the address bar");
  expectEq(await page.locator("[data-new-password] h2").textContent(), "Choose a new password", "heading");
  await page.fill("#np-pw", "short");
  await page.locator("#new-password-form [type=submit]").click();
  expectEq(await page.locator("#np-pw").getAttribute("aria-invalid"), "true", "short password flagged");
  await page.fill("#np-pw", "a much better passphrase");
  await page.locator("#new-password-form [type=submit]").click();
  await page.locator("[data-reset-done]").waitFor({ state: "visible", timeout: 5000 });
  expectEq(await page.locator("[data-reset-done]").isVisible(), true, "password changed");
  await page.click("[data-reset-done] [data-back-signin]");
  expectEq(await page.locator("[data-signin-view]").isVisible(), true, "back on sign-in");
  // Forgot password still opens after a completed reset.
  await page.click("[data-forgot]");
  expectEq(await page.locator("[data-reset-view] h2").textContent(), "Reset your password", "request step restored");
  expectEq(await page.locator("#rs-email").isVisible(), true, "email field back");
});

await check("reset link: an old ?token= link still works, and Cancel returns to sign-in", async (page) => {
  await page.goto(`${BASE}/reset-password?token=stub-good`);
  await page.waitForURL((u) => u.pathname === "/sign-in", { timeout: 5000 });
  await ready(page);
  await page.locator("#np-pw").waitFor({ timeout: 5000 });
  await page.click("[data-np-cancel]");
  expectEq(await page.locator("[data-signin-view]").isVisible(), true, "sign-in shown");
  expectEq(await page.locator("[data-new-password]").isVisible(), false, "new-password form hidden");
  await page.click("[data-forgot]");
  expectEq(await page.locator("[data-reset-view]").isVisible(), true, "forgot password reopens after cancel");
});

await check("reset link (expired): says so", async (page) => {
  await page.goto(`${BASE}/reset-password#token=stub-used`);
  await page.waitForURL((u) => u.pathname === "/sign-in", { timeout: 5000 });
  await ready(page);
  await page.locator("#np-pw").waitFor({ timeout: 5000 });
  await page.fill("#np-pw", "a much better passphrase");
  await page.locator("#new-password-form [type=submit]").click();
  await page.locator("[data-banner='signin']").filter({ hasText: "expired" }).waitFor({ timeout: 5000 });
  const t = await page.locator("[data-banner='signin']").textContent();
  if (!t?.startsWith("That reset link has expired")) throw new Error(`banner: ${t}`);
  expectEq(await page.locator("[data-signin-view]").isVisible(), true, "back on sign-in");
});

await check("unknown URLs get the design's 404 in the app shell", async (page) => {
  const res = await page.goto(`${BASE}/lorx/lorx/blob/main/nope`);
  expectEq(res.status(), 404, "status");
  await ready(page);
  expectEq(await page.evaluate(() => document.body.classList.contains("app")), true, "app shell");
  expectEq(await page.locator(".code-big").textContent(), "404", "error code");
});

// The design reloads on every navigation, so its timers die with the page; ours must be cleared on leave.
for (const [from, wait] of [["/repo-new", 10000], ["/agents", 30000]]) {
  await check(`timers on ${from} stop when you leave it`, async (page) => {
    await page.goto(`${BASE}${from}`);
    await ready(page);
    await page.click(".app-links >> text=Dashboard");
    await page.waitForURL(`${BASE}/dashboard`);
    await page.waitForTimeout(wait);
    expectEq(await page.locator(".toast.show").count(), 0, "stray toast from the previous page");
  });
}

await check("company: the contact form writes the email in the visitor's mail app", async (page) => {
  await page.goto(`${BASE}/company`);
  await ready(page);
  await page.locator("#contact-form [type=submit]").click();
  if ((await page.locator("#contact-form [aria-invalid='true']").count()) === 0) throw new Error("contact empty submit not flagged");
  // No server takes the message: it becomes a mailto: link to Lorx, filled in, and clicked.
  await page.evaluate(() => {
    window.__mailto = null;
    document.addEventListener("click", (e) => {
      const a = e.target.closest?.("a[href^='mailto:']");
      if (a) { window.__mailto = a.href; e.preventDefault(); }
    }, true);
  });
  await page.fill("#cf-name", "Ada Lovelace");
  await page.fill("#cf-email", "ada@example.com");
  await page.selectOption("#cf-topic", "Press");
  await page.fill("#cf-msg", "Could we write about Lorx next month?");
  await page.locator("#contact-form [type=submit]").click();
  const to = await page.evaluate(() => window.__mailto);
  if (!to?.startsWith("mailto:hello@lorx.space?")) throw new Error(`no mailto to Lorx: ${to}`);
  const q = new URLSearchParams(to.split("?")[1]);
  expectEq(q.get("subject"), "Press: a message from Ada Lovelace", "subject");
  if (!q.get("body").includes("ada@example.com")) throw new Error("the reply address is not in the body");
  expectEq(await page.locator(".form-card.done [data-sent-email]").textContent(), "ada@example.com", "sent state");
});

await check("about: quote words wrapped exactly once", async (page) => {
  await page.goto(`${BASE}/about`);
  await ready(page);
  expectEq(await page.locator("[data-quote] .w .w").count(), 0, "nested word spans");
  if ((await page.locator("[data-quote] .w").count()) === 0) throw new Error("quote not wrapped");
});

await check("client navigation keeps behaviours wired once", async (page) => {
  await page.goto(BASE);
  await ready(page);
  await page.click(".nav-links >> text=Pricing");
  await page.waitForURL(`${BASE}/pricing`);
  await page.click(".nav-links >> text=Docs");
  await page.waitForURL(`${BASE}/docs`);
  await page.click(".nav-links >> text=Pricing");
  await page.waitForURL(`${BASE}/pricing`);
  await ready(page);
  const items = page.locator("[data-accordion] > *");
  await items.nth(1).locator("button").click();
  expectEq(await items.nth(1).evaluate((i) => i.classList.contains("open")), true, "accordion toggled exactly once");
});

await browser.close();
server.kill(); stubApi.close();
if (errors.length) {
  failures++;
  console.log(`FAIL console/page errors:\n  ${errors.join("\n  ")}`);
}
console.log(failures ? `\n${failures} failing` : "\nAll interactions pass");
process.exit(failures ? 1 : 0);
