// End to end against a real lorx-server: sign up in the browser, verify with the emailed code,
// land on the dashboard; sign out and back in through the sign-in gate; approve `bit auth login`
// on /device, confirming with the password; then stop the API and check the site says so.
// The browser sends a forged X-Forwarded-For throughout: the API must never believe it.
// Needs `cargo build -p lorx-server -p bit` and `bun run build` first.
//
//   node scripts/e2e-auth.mjs
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";
import { needFreePorts } from "./free-port.mjs";

const ROOT = new URL("..", import.meta.url).pathname;
const REPO = join(ROOT, "../..");
const API_PORT = 4061, SITE_PORT = 4062;
await needFreePorts(API_PORT, SITE_PORT);
const SITE = `http://localhost:${SITE_PORT}`;
const dir = mkdtempSync(join(tmpdir(), "lorx-e2e-"));

// lorx-server, with mail written to its log (the code is read from there).
const config = join(dir, "lorx.toml");
writeFileSync(
  config,
  `listen = "127.0.0.1:${API_PORT}"\npublic_url = "${SITE}"\nweb_url = "${SITE}"\n[auth]\nbreach_check = false\nproxy_hops = 1\ndevice_poll_interval_secs = 1\nstep_up_grace_secs = 0\n`,
);
const apiLog = join(dir, "api.log");
const api = spawn(join(REPO, "target/debug/lorx"), ["serve", "--config", config, "--data", join(dir, "data")], {
  stdio: ["ignore", "pipe", "pipe"],
});
let logText = "";
api.stdout.on("data", (d) => (logText += d));
api.stderr.on("data", (d) => (logText += d));
const site = spawn("bunx", ["next", "start", "-p", String(SITE_PORT)], {
  cwd: ROOT,
  stdio: "ignore",
  env: { ...process.env, LORX_API_ORIGIN: `http://127.0.0.1:${API_PORT}` },
});
const stop = () => {
  api.kill();
  site.kill();
  writeFileSync(apiLog, logText);
};
// A failed step throws: stop the servers then too, or the next run talks to this one's.
process.on("uncaughtException", (e) => {
  console.error(e);
  stop();
  process.exit(1);
});
const fail = (msg) => {
  console.error(`FAIL ${msg}\n  (server log: ${apiLog})`);
  stop();
  process.exit(1);
};
for (let i = 0; ; i++) {
  try {
    if ((await fetch(`${SITE}/api/v1/health`)).ok) break;
  } catch {}
  if (i > 120) fail("servers did not start");
  await new Promise((r) => setTimeout(r, 500));
}

const codeFor = async (email) => {
  for (let i = 0; i < 40; i++) {
    const m = [...logText.matchAll(new RegExp(`to=${email.replace(/[.@]/g, "\\$&")}[^\\n]*?(\\d{6}) is your Lorx code`, "g"))].pop()
      ?? [...logText.matchAll(/(\d{6}) is your Lorx code/g)].pop();
    if (m) return m[1];
    await new Promise((r) => setTimeout(r, 250));
  }
  fail(`no code mailed to ${email}`);
};

const browser = await chromium.launch({ chromiumSandbox: true });
// No trusted proxy in front of the site here (LORX_TRUSTED_PROXY_HOPS unset), so the site must
// drop this header and the API see the site's own address.
const FORGED = "6.6.6.6";
const page = await (await browser.newContext({ extraHTTPHeaders: { "x-forwarded-for": FORGED } })).newPage();
const step = (name) => console.log(`ok   ${name}`);

// 1. Signed out, the app sends you to sign in.
await page.goto(`${SITE}/dashboard`);
if (!page.url().includes("/sign-in")) fail(`signed-out /dashboard went to ${page.url()}`);
step("signed out, /dashboard sends you to sign in");

// 2. Sign up, verify, land on the dashboard.
await page.goto(`${SITE}/register`);
await page.waitForSelector('#main[data-behaviors="ready"]');
await page.fill("#r-first", "Anna Okafor");
await page.fill("#r-last", "anna");
await page.fill("#r-email", "anna@lorx.test");
await page.fill("#r-pw", "a sensible passphrase");
await page.check('input[type="checkbox"][required]');
await page.click('[data-step="1"] button[type="submit"], [data-step="1"] .btn-dark');
await page.click('[data-step="2"] button[type="submit"], [data-step="2"] .btn-dark');
await page.waitForSelector('[data-step="3"]:not([hidden])');
const code = await codeFor("anna@lorx.test");
const boxes = await page.$$("[data-otp] input");
for (let i = 0; i < 6; i++) await boxes[i].fill(code[i]);
await page.click('[data-step="3"] button[type="submit"], [data-step="3"] .btn-dark');
await page.waitForURL(`${SITE}/dashboard`, { timeout: 10000 }).catch(() => fail(`after verifying, stayed on ${page.url()}`));
step("sign up, verify with the emailed code, land on the dashboard");

// 3. Sign out; sign in through the gate and come back to where you were going.
// React keeps a hidden copy of the page while it streams in; the load event comes after the stream.
await page.waitForLoadState("load");
await page.waitForFunction(() => document.querySelectorAll("#m-me").length === 1);
await page.click('[data-dd="m-me"]');
await page.locator("#m-me").getByText("Sign out").click();
await page.waitForURL((u) => !u.pathname.startsWith("/dashboard"), { timeout: 10000 });
const me = await page.evaluate(() => fetch("/api/v1/me").then((r) => r.status));
if (me !== 401) fail(`after signing out /me answered ${me}`);
await page.goto(`${SITE}/change-requests`);
await page.waitForSelector('#main[data-behaviors="ready"]');
await page.fill("#s-email", "anna@lorx.test");
await page.fill("#s-pw", "a sensible passphrase");
await page.click("#signin-form .btn-dark, #signin-form button[type=submit]");
await page.waitForURL(`${SITE}/change-requests`, { timeout: 10000 }).catch(() => fail(`after signing in, landed on ${page.url()}`));
step("sign out, then sign in through the gate and return to /change-requests");

// 4. bit auth login, approved on /device.
const home = join(dir, "home");
const bit = spawn(join(REPO, "target/debug/bit"), ["auth", "login", `http://127.0.0.1:${API_PORT}`, "--no-signing-key"], {
  env: {
    PATH: process.env.PATH,
    HOME: home,
    XDG_CONFIG_HOME: join(dir, "config"),
    GIT_CONFIG_GLOBAL: join(dir, "gitconfig"),
    LORX_TEST_KEYRING_DIR: join(dir, "keyring"),
    LORX_NO_BROWSER: "1",
  },
  stdio: ["ignore", "pipe", "pipe"],
});
let bitOut = "";
bit.stdout.on("data", (d) => (bitOut += d));
bit.stderr.on("data", (d) => (bitOut += d));
let userCode;
for (let i = 0; i < 40 && !userCode; i++) {
  userCode = bitOut.match(/one-time code: ([A-Z]{4}-[A-Z]{4})/)?.[1];
  await new Promise((r) => setTimeout(r, 250));
}
if (!userCode) fail(`bit showed no code:\n${bitOut}`);
await page.goto(`${SITE}/device?code=${userCode}`);
await page.waitForSelector("[data-code]");
await page.click("[data-cf] button[type=submit], [data-cf] .btn-dark, [data-cf] .btn.pri");
await page.waitForSelector("[data-allow]");
const confirmText = await page.locator("[data-card]").innerText();
if (confirmText.includes(FORGED)) fail("the forged X-Forwarded-For reached the API");
if (confirmText.includes("different network")) fail(`bit and the browser, both on this machine, were told apart:\n${confirmText}`);
// No step-up grace here: approving asks for the password first.
await page.click("[data-allow]");
await page.waitForSelector("#su-pw", { state: "visible", timeout: 10000 }).catch(() => fail("approving did not ask for the password"));
await page.fill("#su-pw", "a sensible passphrase");
await page.click("[data-allow]");
await page.waitForSelector("text=bit is signed in", { timeout: 10000 }).catch(() => fail("the device page did not confirm"));
const exited = await new Promise((r) => bit.on("exit", r));
if (exited !== 0 || !bitOut.includes("Signed in as anna")) fail(`bit auth login did not finish:\n${bitOut}`);
step("bit auth login, approved on /device with the password; the forged address was ignored");

// 5. Forgot the password: the emailed link opens the reset step, and the new password works.
await page.goto(`${SITE}/register#signin`);
await page.waitForSelector('#main[data-behaviors="ready"]');
await page.click("[data-forgot]");
await page.fill("#rs-email", "anna@lorx.test");
await page.click("#reset-form button[type=submit]");
let resetLink;
for (let i = 0; i < 40 && !resetLink; i++) {
  resetLink = [...logText.matchAll(/https?:\/\/[^\s"]*\/reset-password#token=[A-Za-z0-9_-]+/g)].pop()?.[0];
  await new Promise((r) => setTimeout(r, 250));
}
if (!resetLink) fail("no reset link was mailed");
await page.goto(resetLink);
await page.waitForSelector("#np-pw", { timeout: 10000 }).catch(() => fail(`the reset link opened ${page.url()}, not the reset step`));
await page.fill("#np-pw", "an even better passphrase");
await page.click("#new-password-form button[type=submit]");
await page.waitForSelector("[data-reset-done]:not([hidden])", { timeout: 10000 }).catch(() => fail("setting the new password did not show the changed screen"));
await page.click("[data-reset-done] [data-back-signin]");
await page.waitForSelector("[data-signin-view]:not([hidden])", { timeout: 10000 }).catch(() => fail("the changed screen did not return to sign-in"));
await page.fill("#s-email", "anna@lorx.test");
await page.fill("#s-pw", "an even better passphrase");
await page.click("#signin-form .btn-dark, #signin-form button[type=submit]");
await page.waitForURL(`${SITE}/dashboard`, { timeout: 10000 }).catch(() => fail(`signing in with the new password landed on ${page.url()}`));
step("forgot password: the emailed link sets a new one, and it signs in");

// 6. The API stops answering: the proxy says so in the API's error shape, and app pages show
// the design's 500 screen, not Next's.
api.kill();
await new Promise((r) => api.on("exit", r));
const down = await page.evaluate(() => fetch("/api/v1/me").then(async (r) => [r.status, (await r.json()).error?.code]));
if (down[0] !== 502 || down[1] !== "api_unreachable") fail(`with the API down, /api/v1/me answered ${down}`);
await page.goto(`${SITE}/dashboard`);
await page.waitForSelector("text=Lorx hit an error loading this page", { timeout: 10000 }).catch(() => fail("no error screen with the API down"));
step("API down: 502 api_unreachable from the proxy, the error screen in the app");

await browser.close();
stop();
console.log("all end-to-end checks passed");
