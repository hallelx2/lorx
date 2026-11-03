// End-to-end check of the dashboard, account pages and creating a repository, against a real
// lorx-server (through a running site). It signs in as a designated test account, reads what the
// API says that account has, and checks the pages show exactly that; creates a private
// repository through /new (after checking that bad input is refused in place), then deletes it
// again; and signs out through the account menu.
//
//   LORX_API_ORIGIN=https://api.lorx.space bun run dev -- -p 4051     # in one terminal
//   SITE=http://localhost:4051 LORX_E2E_USERNAME=… LORX_E2E_PASSWORD=… node scripts/e2e-repos.mjs
//
// Never pass a real person's account: the check creates and deletes a repository. Screenshots
// go to verify-out/e2e-repos-*.png.
import { chromium } from "playwright";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";

const SITE = (process.env.SITE ?? "http://localhost:4051").replace(/\/+$/, "");
const USER = process.env.LORX_E2E_USERNAME;
const PASSWORD = process.env.LORX_E2E_PASSWORD;
if (!USER || !PASSWORD) {
  console.error("Set LORX_E2E_USERNAME and LORX_E2E_PASSWORD to a test account.");
  process.exit(2);
}
const OUT = join(new URL("..", import.meta.url).pathname, "verify-out");
await mkdir(OUT, { recursive: true });

let failed = 0;
const step = (m) => console.log(`ok   ${m}`);
const fail = (m) => {
  failed++;
  console.log(`FAIL ${m}`);
};
const check = (cond, m) => (cond ? step(m) : fail(m));

const browser = await chromium.launch({ chromiumSandbox: true });
const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
const page = await context.newPage();
const consoleErrors = [];
page.on("console", (m) => m.type() === "error" && consoleErrors.push(m.text()));
const shot = (name) => page.screenshot({ path: join(OUT, `e2e-repos-${name}.png`), fullPage: true });
const mainText = () => page.locator("main").innerText();

/** Calls the API from the page, as the browser would (cookie, and CSRF for unsafe methods). */
const call = (method, path, body, headers = {}) =>
  page.evaluate(
    async ({ method, path, body, headers }) => {
      const h = { ...headers };
      if (!["GET", "HEAD"].includes(method)) {
        const t = await (await fetch("/api/v1/auth/csrf", { credentials: "include" })).json();
        h["x-csrf-token"] = t.token;
        if (body !== undefined) h["content-type"] = "application/json";
      }
      const r = await fetch(`/api/v1${path}`, { method, headers: h, credentials: "include", body: body === undefined ? undefined : JSON.stringify(body) });
      const text = await r.text();
      let json = null;
      try {
        json = JSON.parse(text);
      } catch {}
      return { status: r.status, json };
    },
    { method, path, body, headers },
  );

// 1. Signed out.
await page.goto(`${SITE}/dashboard`);
check(new URL(page.url()).pathname === "/register", `signed out, /dashboard goes to sign in (${page.url()})`);
await page.goto(`${SITE}/new`);
check(new URL(page.url()).pathname === "/register", "signed out, /new goes to sign in");
const nobody = `no-such-account-${Date.now().toString(36)}`;
const res404 = await page.goto(`${SITE}/${nobody}`);
check(res404.status() === 404 && (await mainText()).includes("There’s nothing here"), `/${nobody} is a 404 with the design's error page (${res404.status()})`);
await shot("404");
const publicRepos = (await call("GET", `/users/${USER}/repos?limit=100`)).json.items;
await page.goto(`${SITE}/${USER}`);
{
  const text = await mainText();
  const leaks = publicRepos.filter((r) => r.visibility !== "public");
  check(leaks.length === 0, "signed out, the API lists only public repositories");
  check(publicRepos.every((r) => text.includes(r.full_name)), `signed out, /${USER} lists its ${publicRepos.length} public repositories`);
  if (!publicRepos.length) check(text.includes("has no public repositories"), "and says there are none");
}

// 2. Sign in.
const signin = await call("POST", "/auth/signin", { username_or_email: USER, password: PASSWORD });
check(signin.status === 200, `signed in (${signin.status})`);
const me = (await call("GET", "/me")).json;
const mine = [];
for (let cursor = ""; ; ) {
  const r = (await call("GET", `/users/${me.username}/repos?limit=100${cursor ? `&cursor=${cursor}` : ""}`)).json;
  mine.push(...r.items);
  if (!r.next_cursor) break;
  cursor = r.next_cursor;
}
console.log(`     ${me.username} has ${mine.length} repositories`);

// 3. Dashboard.
await page.goto(`${SITE}/dashboard`);
await page.waitForSelector('#main[data-behaviors="ready"]');
{
  const text = await mainText();
  check(new URL(page.url()).pathname === "/dashboard", "signed in, the dashboard renders");
  check(mine.every((r) => text.includes(r.full_name)), "every repository the API lists is on the dashboard");
  check(mine.every((r) => !r.description || text.includes(r.description)), "with its description");
  check((await page.locator("[data-repo-rows] .row").count()) === mine.length, "one row per repository");
  for (const sample of ["anna", "runner-images", "LX-123", "lorx-hosted-01", "Cycle 14"]) check(!text.includes(sample), `no design sample data ("${sample}")`);
  check((await page.locator(".na").count()) >= 4, "sections without an API say they are not available yet");
  const href = await page.locator("[data-repo-rows] .row .t a").first().getAttribute("href");
  if (mine[0]) check(href === `/${mine[0].owner.username}/${mine[0].name}`, `rows link to /{owner}/{repo} (${href})`);
  await shot("dashboard");
  await page.setViewportSize({ width: 390, height: 900 });
  check((await page.evaluate(() => document.documentElement.scrollWidth)) <= 390, "no sideways scroll on a phone");
  await shot("dashboard-390");
  await page.setViewportSize({ width: 1440, height: 1000 });
  if (mine.length) {
    await page.fill("#rf", mine[0].name.slice(0, 3));
    const visible = await page.locator("[data-repos] .repo:not([hidden])").count();
    const want = mine.filter((r) => r.full_name.toLowerCase().includes(mine[0].name.slice(0, 3).toLowerCase())).length;
    check(visible === want, `finding a repository filters the rail (${visible} of ${mine.length})`);
    await page.fill("#rf", "zzzz-no-match");
    check(await page.locator("[data-no-repos]").isVisible(), "no match says so");
    await page.fill("#rf", "");
  }
}

// 4. Account page, and the design's old routes.
await page.goto(`${SITE}/profile`);
check(new URL(page.url()).pathname === `/${me.username}`, `/profile goes to /${me.username}`);
await page.waitForSelector('#main[data-behaviors="ready"]');
{
  await page.click('[aria-controls="p-repos"]');
  const text = await page.locator("#p-repos").innerText();
  check(mine.every((r) => text.includes(r.full_name)), "your page lists every repository, private ones too");
  check((await page.locator(".me-card h1").innerText()) === (me.name || me.username), "with your name");
  await shot("profile");
}
await page.goto(`${SITE}/repo-new`);
check(new URL(page.url()).pathname === "/new", "/repo-new goes to /new");

// 5. Creating a repository: bad input first.
await page.waitForSelector('#main[data-behaviors="ready"]');
await page.fill("#nr-name", "bad name!");
await page.click('[data-new-repo-page] button[type="submit"]');
check(await page.locator('[data-new-repo-page] [data-err-for="name"]').isVisible(), "a bad name is refused in place");
if (mine[0]) {
  await page.fill("#nr-name", mine[0].name);
  await page.click('[data-new-repo-page] button[type="submit"]');
  await page.waitForSelector('[data-new-repo-page] [data-err-for="name"]:not([hidden])');
  const msg = await page.locator('[data-new-repo-page] [data-err-for="name"]').innerText();
  check(/already/i.test(msg), `a taken name shows the server's answer in place ("${msg}")`);
}
// The "New repository" dialog (command palette) goes to the same API.
await page.keyboard.press("Control+k");
await page.fill("#pq", "New repository");
await page.keyboard.press("Enter");
await page.waitForSelector("#new-repo[open]");
check((await page.locator("#nr-o option").allInnerTexts()).join() === me.username, "the dialog offers your account as the owner, and nothing made up");
if (mine[0]) {
  await page.fill("#nr-n", mine[0].name);
  await page.click('#new-repo button[type="submit"]');
  await page.waitForSelector('#new-repo [data-err-for="name"]:not([hidden])');
  check(/already/i.test(await page.locator('#new-repo [data-err-for="name"]').innerText()), "the dialog shows the server's answer in place too");
}
await page.keyboard.press("Escape");

const name = `e2e-${Date.now().toString(36)}`;
await page.fill("#nr-name", name);
await page.fill("#nr-branch", "bad..branch");
await page.click('[data-new-repo-page] button[type="submit"]');
await page.waitForSelector('[data-new-repo-page] [data-err-for="default_branch"]:not([hidden])');
check(true, `the server's field error shows under its field ("${await page.locator('[data-err-for="default_branch"]').innerText()}")`);
await shot("new-errors");
await page.fill("#nr-branch", "");
await page.fill("#nr-desc", "Created by scripts/e2e-repos.mjs; deleted at the end of the run.");
await page.check('input[name="visibility"][value="private"]');
await page.uncheck('input[name="init_readme"]');
await Promise.all([page.waitForURL((u) => u.pathname === `/${me.username}/${name}`, { timeout: 15000 }).catch(() => fail(`after creating, stayed on ${page.url()}`)), page.click('[data-new-repo-page] button[type="submit"]')]);
const created = (await call("GET", `/repos/${me.username}/${name}`)).json;
check(created?.visibility === "private" && created?.empty === true, `created ${me.username}/${name}: private and empty, as asked`);
await page.goto(`${SITE}/dashboard`);
check((await mainText()).includes(`${me.username}/${name}`), "the new repository is on the dashboard");

// 6. Clean up: deleting needs a step-up.
const up = await call("POST", "/auth/step-up", { password: PASSWORD });
const del = await call("DELETE", `/repos/${me.username}/${name}`, undefined, { "x-lorx-step-up": up.json?.step_up_id ?? "" });
check(del.status === 204, `deleted ${me.username}/${name} again (${del.status})`);

// 7. Sign out through the account menu.
await page.goto(`${SITE}/dashboard`);
await page.waitForSelector('#main[data-behaviors="ready"]');
await page.click('[data-dd="m-me"]');
check((await page.locator("#m-me a", { hasText: "Your profile" }).getAttribute("href")) === `/${me.username}`, "the account menu links to your page");
await Promise.all([page.waitForURL((u) => u.pathname === "/", { timeout: 10000 }), page.click("#m-me a:has-text('Sign out')")]);
check((await call("GET", "/me")).status === 401, "Sign out ended the session on the server");
await page.goto(`${SITE}/dashboard`);
check(new URL(page.url()).pathname === "/register", "and the dashboard asks to sign in again");

// Expected: the API's refusals above, and React's development-only warning about the theme
// script in components/DesignHead.tsx (it runs from the server HTML, before hydration, on purpose).
const relevant = consoleErrors.filter((e) => !/Failed to load resource: the server responded with a status of (401|404|409|422)/.test(e) && !/Encountered a script tag while rendering React component/.test(e));
check(relevant.length === 0, `no console errors${relevant.length ? `: ${relevant.join(" | ")}` : ""}`);
await browser.close();
console.log(failed ? `\n${failed} check(s) failed` : "\nall checks passed");
process.exit(failed ? 1 : 0);
