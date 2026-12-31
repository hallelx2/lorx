// Behaviour check of the sign-in pages and the app shell, on the stub API. The public site has its
// own: `bun run test:design`.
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
  page.on("console", (m) => m.type() === "error" && !(name.includes("404") && /status of 404/.test(m.text())) && !(/refused/.test(name) && /status of 401/.test(m.text())) && !(/reset link \(expired\)/.test(name) && /status of 400/.test(m.text())) && !(/choose a new password/.test(name) && /status of 422/.test(m.text())) && !(/^account/.test(name) && /status of 403/.test(m.text())) && errors.push(`${name}: ${m.text()}`));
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
  await page.goto(`${BASE}/register?return=${encodeURIComponent("/actions?status=failed")}#signin`);
  await ready(page);
  await page.fill("#s-email", "hallelx2@lorx.dev");
  await page.fill("#s-pw", STUB_PASSWORD);
  await page.locator("#signin-form [type=submit]").click();
  await page.waitForURL(`${BASE}/actions?status=failed`, { timeout: 5000 });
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

const GOOGLE = { id: "01JIDENTITY00000000000GOOG", provider: "google", login: "me@example.com", email: "me@example.com", created_at: "2026-12-01T00:00:00Z", last_used_at: null };
const GITHUB = { id: "01JIDENTITY00000000000GITH", provider: "github", login: "octo", email: "octo@example.com", created_at: "2026-12-01T00:00:00Z", last_used_at: null };
/** The address the page tries to leave for, without going there. */
const leavingFor = async (page, act) => {
  let to = "";
  await page.route(/\/api\/v1\/auth\/(github|google)\/start/, (route) => {
    to = route.request().url();
    return route.fulfill({ status: 200, contentType: "text/html", body: "<p>provider</p>" });
  });
  await act();
  await page.getByText("provider", { exact: true }).waitFor({ timeout: 5000 });
  return new URL(to);
};

await check("sign-in offers only the providers the server has", async (page) => {
  for (const [providers, github, google] of [[{}, false, false], [{ google: true }, false, true], [{ github: true, google: true }, true, true]]) {
    stubApi.set({ providers });
    await page.goto(`${BASE}/sign-in`, { waitUntil: "networkidle" });
    await ready(page);
    const shown = (name) => page.locator("[data-signin-view]").getByText(name).isVisible();
    expectEq(await shown("GitHub"), github, `GitHub with ${JSON.stringify(providers)}`);
    expectEq(await shown("Google"), google, `Google with ${JSON.stringify(providers)}`);
  }
  const to = await leavingFor(page, () => page.locator("[data-signin-view]").getByText("Google").click());
  expectEq(to.pathname, "/api/v1/auth/google/start", "Google sign-in address");
});

await check("account: Google links, and unlinks after the password", async (page) => {
  stubApi.set({ providers: { github: true, google: true }, identities: [GOOGLE] });
  await page.goto(`${BASE}/settings/account#security`);
  const row = (id) => page.locator(`[data-method='${id}']`);
  await row("google").getByText("Google · me@example.com").waitFor({ timeout: 5000 });
  await row("github").getByRole("button", { name: "Link", exact: true }).waitFor();
  await row("google").getByRole("button", { name: "Unlink" }).click();
  await page.getByRole("button", { name: "Unlink Google" }).click();
  await page.fill("#su-pw", STUB_PASSWORD);
  await page.getByRole("button", { name: "Confirm", exact: true }).click();
  await row("google").getByText("Not linked. Link it to sign in with Google.").waitFor({ timeout: 5000 });
  const to = await leavingFor(page, () => row("google").getByRole("button", { name: "Link", exact: true }).click());
  expectEq(`${to.pathname} ${to.searchParams.get("intent")}`, "/api/v1/auth/google/start link", "link address");
  expectEq(Boolean(to.searchParams.get("step_up")), true, "link carries the confirmation");
});

for (const [identity, name, other] of [[GOOGLE, "Google", "GitHub"], [GITHUB, "GitHub", "Google"]]) {
  await check(`account without a password (refused, then ${name}) confirms with ${name}`, async (page) => {
    stubApi.set({ passwordless: true, providers: { github: true, google: true }, identities: [identity] });
    await page.goto(`${BASE}/settings/account#security`);
    const row = page.locator(`[data-method='${identity.provider}']`);
    await row.getByRole("button", { name: "Unlink" }).click();
    await page.getByRole("button", { name: `Unlink ${name}` }).click();
    const go = page.getByRole("button", { name: `Confirm with ${name}` });
    await go.waitFor({ timeout: 5000 });
    expectEq(await page.getByRole("button", { name: `Confirm with ${other}` }).count(), 0, `${other} is not offered`);
    const to = await leavingFor(page, () => go.click());
    expectEq(`${to.pathname} ${to.searchParams.get("intent")}`, `/api/v1/auth/${identity.provider}/start step_up`, "confirmation address");
  });
}

await check("account on a phone: the open section's tab is in view", async (page) => {
  await page.setViewportSize({ width: 320, height: 640 });
  await page.goto(`${BASE}/settings/account#security`);
  const tab = page.locator(".snav a.on", { hasText: "Sign-in and security" });
  await tab.waitFor({ timeout: 5000 });
  await page.waitForTimeout(300);
  const [t, n] = [await tab.boundingBox(), await page.locator(".snav").boundingBox()];
  expectEq(t.x >= n.x - 1 && t.x + t.width <= n.x + n.width + 1, true, "tab inside the menu");
});
stubApi.reset();

await check("unknown URLs get the design's 404 in the app shell", async (page) => {
  const res = await page.goto(`${BASE}/lorx/lorx/blob/main/nope`);
  expectEq(res.status(), 404, "status");
  await ready(page);
  expectEq(await page.evaluate(() => document.body.classList.contains("app")), true, "app shell");
  expectEq(await page.locator(".errpage .eyebrow").textContent(), "404", "error code");
});

await check("client navigation keeps behaviours wired once", async (page) => {
  await page.goto(`${BASE}/dashboard`);
  await ready(page);
  for (const [name, path] of [["Runners", "/settings/runners"], ["All runs", "/actions"], ["Integrations", "/settings/integrations"], ["Runners", "/settings/runners"]]) {
    await page.locator("aside").getByRole("link", { name }).click();
    await page.waitForURL(`${BASE}${path}`);
    await ready(page);
  }
  // Wired twice, a toggle would open and close again.
  await page.click('[data-dd="m-me"]');
  expectEq(await page.locator("#m-me").isVisible(), true, "the account menu opens on one click");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+k");
  expectEq(await page.locator("#pal").evaluate((d) => d.open), true, "the command palette opens on one press");
});

await browser.close();
server.kill(); stubApi.close();
if (errors.length) {
  failures++;
  console.log(`FAIL console/page errors:\n  ${errors.join("\n  ")}`);
}
console.log(failures ? `\n${failures} failing` : "\nAll interactions pass");
process.exit(failures ? 1 : 0);
