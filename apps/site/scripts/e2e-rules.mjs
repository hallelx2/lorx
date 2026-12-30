// End to end against a real lorx-server (HAL-1646): an admin adds, changes and removes branch
// rules on /{owner}/{repo}/settings/rules, confirming with the password, and the server holds
// exactly what the page shows; a push the rule forbids is refused by git; someone who can only
// read sees the rules without the controls, and no Settings tab.
// Needs `cargo build -p lorx-server` (or LORX_BIN) and `bun run build` first.
//
//   node scripts/e2e-rules.mjs
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";

const ROOT = new URL("..", import.meta.url).pathname;
const REPO = join(ROOT, "../..");
const LORX = process.env.LORX_BIN ?? join(REPO, "target/debug/lorx");
const API_PORT = 4071, SITE_PORT = 4072;
const SITE = `http://localhost:${SITE_PORT}`;
const dir = mkdtempSync(join(tmpdir(), "lorx-e2e-rules-"));

const config = join(dir, "lorx.toml");
writeFileSync(
  config,
  `listen = "127.0.0.1:${API_PORT}"\npublic_url = "http://127.0.0.1:${API_PORT}"\nweb_url = "${SITE}"\n[auth]\nbreach_check = false\nproxy_hops = 1\nstep_up_grace_secs = 0\n`,
);
const api = spawn(LORX, ["serve", "--config", config, "--data", join(dir, "data")], { stdio: ["ignore", "pipe", "pipe"] });
let log = "";
api.stdout.on("data", (d) => (log += d));
api.stderr.on("data", (d) => (log += d));
const site = spawn("bunx", ["next", "start", "-p", String(SITE_PORT)], {
  cwd: ROOT,
  stdio: "ignore",
  env: { ...process.env, LORX_API_ORIGIN: `http://127.0.0.1:${API_PORT}` },
});
let failed = 0;
const stop = () => {
  api.kill();
  site.kill();
  writeFileSync(join(dir, "api.log"), log);
};
const ok = (m) => console.log(`ok   ${m}`);
const fail = (m) => {
  failed++;
  console.log(`FAIL ${m}`);
};
const die = (m) => {
  console.log(`FAIL ${m}\n  (server log: ${join(dir, "api.log")})`);
  stop();
  process.exit(1);
};
// Whatever throws, the servers this started are stopped: a leftover on these ports would answer
// the next run.
process.on("uncaughtException", (e) => die(e.stack ?? String(e)));
process.on("unhandledRejection", (e) => die(e?.stack ?? String(e)));
for (let i = 0; ; i++) {
  try {
    if ((await fetch(`${SITE}/api/v1/health`)).ok) break;
  } catch {}
  if (i > 120) die("servers did not start");
  await new Promise((r) => setTimeout(r, 500));
}

const PASSWORD = "a sensible passphrase";
const codeFor = async (email) => {
  for (let i = 0; i < 40; i++) {
    const plain = log.replace(/\x1b\[[0-9;]*m/g, "");
    const m = [...plain.matchAll(new RegExp(`to=${email.replace(/[.@]/g, "\\$&")}[^\\n]*?(\\d{6}) is your Lorx code`, "g"))].pop();
    if (m) return m[1];
    await new Promise((r) => setTimeout(r, 250));
  }
  die(`no code mailed to ${email}`);
};

const browser = await chromium.launch({ chromiumSandbox: true });
async function signUp(name, username, email) {
  const page = await (await browser.newContext()).newPage();
  page.on("pageerror", (e) => fail(`${username}: page error on ${page.url()}: ${e.message.slice(0, 160)}`));
  await page.goto(`${SITE}/register`);
  await page.waitForSelector('#main[data-behaviors="ready"]');
  await page.fill("#r-first", name);
  await page.fill("#r-last", username);
  await page.fill("#r-email", email);
  await page.fill("#r-pw", PASSWORD);
  await page.check('input[type="checkbox"][required]');
  await page.click('[data-step="1"] button[type="submit"]');
  await page.click('[data-step="2"] button[type="submit"]');
  await page.waitForSelector('[data-step="3"]:not([hidden])');
  const code = await codeFor(email);
  const boxes = await page.$$("[data-otp] input");
  for (let i = 0; i < 6; i++) await boxes[i].fill(code[i]);
  await page.click('[data-step="3"] button[type="submit"]');
  await page.waitForURL(`${SITE}/dashboard`, { timeout: 15000 }).catch(() => die(`${username} did not reach the dashboard`));
  return page;
}
// A call from the page, with its session and CSRF token, as the site's own client makes it.
const call = (page, method, path, body, headers = {}) =>
  page.evaluate(
    async ([method, path, body, headers]) => {
      const { token } = await (await fetch("/api/v1/auth/csrf")).json();
      const r = await fetch(path, { method, headers: { "content-type": "application/json", "x-csrf-token": token, ...headers }, body: body ? JSON.stringify(body) : undefined });
      return { status: r.status, body: await r.json().catch(() => null) };
    },
    [method, path, body, headers],
  );
// A call that needs a fresh password confirmation: confirm, then send its id along.
const confirmed = async (page, method, path, body) => {
  const su = await call(page, "POST", "/api/v1/auth/step-up", { password: PASSWORD });
  if (su.status !== 200) die(`step-up answered ${su.status}`);
  return call(page, method, path, body, { "x-lorx-step-up": su.body.step_up_id });
};

// Opens a rule's switches; the default branch's rule starts open.
const openRule = async (page, pattern) => {
  await page.waitForSelector('#main[data-behaviors="ready"]');
  const head = page.locator(`[data-rule="${pattern}"] button.rh`);
  if ((await head.getAttribute("aria-expanded")) !== "true") await head.click();
};

const anna = await signUp("Anna Okafor", "anna", "anna@lorx.test");
let res = await call(anna, "POST", "/api/v1/repos", { name: "app", visibility: "public", init_readme: true });
if (res.status !== 201) die(`creating the repository answered ${res.status}`);
ok("anna signs up and has a repository");

// The Settings tab, and the empty state.
await anna.goto(`${SITE}/anna/app`);
if ((await anna.locator('.tabs a[href$="/app/settings/rules"]').count()) !== 1) fail("an admin sees no Settings tab");
await anna.click('.tabs a[href$="/app/settings/rules"]');
await anna.waitForURL(`${SITE}/anna/app/settings/rules`);
await anna.waitForSelector("[data-no-rules]");
ok("Settings leads to the rules, which start empty");

// Add a rule for main: the password is asked for, then the server holds it.
await anna.click("[data-add-rule]");
if ((await anna.inputValue("[data-add-rule-form] input.inp")) !== "main") fail("the new rule is not seeded with the default branch");
await anna.click("[data-create-rule]");
await anna.waitForSelector("#stepup-pw", { state: "visible" });
await anna.fill("#stepup-pw", PASSWORD);
await anna.click("dialog.modal[open] .btn-dark");
await anna.waitForSelector('[data-rule="main"]', { timeout: 10000 }).catch(() => fail("the new rule never showed"));
res = await call(anna, "GET", "/api/v1/repos/anna/app/rules");
const main = res.body?.items?.find((r) => r.pattern === "main");
if (!main || !main.require_change_request || !main.block_force_push || !main.block_deletion) fail(`server holds ${JSON.stringify(res.body)}`);
else ok("adding a rule asks for the password, and the server holds it");

// git itself now refuses a direct push to main.
const work = join(dir, "work");
execFileSync("git", ["clone", "-q", `http://127.0.0.1:${API_PORT}/anna/app.git`, work]);
writeFileSync(join(work, "x.txt"), "x\n");
const git = (...a) => execFileSync("git", ["-C", work, "-c", "user.name=anna", "-c", "user.email=anna@lorx.test", ...a], { stdio: "pipe" });
git("add", "-A");
git("commit", "-qm", "direct");
const tok = await confirmed(anna, "POST", "/api/v1/user/tokens", { name: "git", expires_in_days: 7, repo_scope: "all_mine", permissions: { code: "write" } });
if (tok.status !== 201) die(`creating a token answered ${tok.status}: ${JSON.stringify(tok.body)}`);
const push = spawn("git", ["-C", work, "push", "-q", `http://anna:${tok.body?.secret}@127.0.0.1:${API_PORT}/anna/app.git`, "HEAD:main"], { stdio: "pipe" });
let pushErr = "";
push.stderr.on("data", (d) => (pushErr += d));
const code = await new Promise((r) => push.on("close", r));
const why = pushErr.split("\n").find((l) => /protected|change request/i.test(l))?.trim();
if (code === 0) fail("a direct push to a protected main went through");
else if (!why) fail(`the push was refused, but not by the rule:\n${pushErr}`);
else ok(`git refuses a direct push to main: ${why}`);

// Change it: turn force-push blocking off.
await anna.goto(`${SITE}/anna/app/settings/rules`);
await openRule(anna, "main");
await anna.click('[data-rule="main"] [aria-label="Block force pushes"]');
await anna.click('[data-rule="main"] [data-save-rule]');
await anna.waitForSelector("#stepup-pw", { state: "visible" });
await anna.fill("#stepup-pw", PASSWORD);
await anna.click("dialog.modal[open] .btn-dark");
for (let i = 0; i < 40; i++) {
  res = await call(anna, "GET", "/api/v1/repos/anna/app/rules");
  if (res.body?.items?.[0]?.block_force_push === false) break;
  await new Promise((r) => setTimeout(r, 250));
}
if (res.body?.items?.[0]?.block_force_push !== false) fail(`saving did not reach the server: ${JSON.stringify(res.body)}`);
else ok("changing a rule saves it");

// A wrong password is refused and asked again; nothing changes.
await anna.goto(`${SITE}/anna/app/settings/rules`);
await openRule(anna, "main");
await anna.click('[data-rule="main"] [data-del-rule]');
// Deleting asks first; keeping it changes nothing.
await anna.waitForSelector('[data-rule="main"] [data-confirm-delete]');
await anna.click('[data-rule="main"] [data-del-rule-confirm]');
await anna.waitForSelector("#stepup-pw", { state: "visible" });
await anna.fill("#stepup-pw", "not the password");
await anna.click("dialog.modal[open] .btn-dark");
await anna.waitForSelector("dialog.modal[open] .err-t", { timeout: 10000 }).catch(async () =>
  die(`a wrong password was not flagged; the page says: ${await anna.locator("[data-rule-error]").allInnerTexts()}`),
);
await anna.fill("#stepup-pw", PASSWORD);
await anna.click("dialog.modal[open] .btn-dark");
await anna.waitForSelector("[data-no-rules]", { timeout: 10000 }).catch(() => fail("the deleted rule is still shown"));
res = await call(anna, "GET", "/api/v1/repos/anna/app/rules");
if (res.body?.items?.length !== 0) fail(`server still holds ${JSON.stringify(res.body)}`);
else ok("a wrong password is asked again; deleting a rule removes it");

// A bad pattern is refused in place (the server checks it before asking for the password).
await anna.click("[data-add-rule]");
await anna.fill("[data-add-rule-form] input.inp", "bad pattern..");
await anna.click("[data-create-rule]");
if (await anna.waitForSelector("[data-add-rule-form] [data-rule-error]", { timeout: 10000 }).then(() => true, () => false)) ok("a bad pattern is refused in place");
else fail("a bad pattern was not refused in place");
res = await confirmed(anna, "POST", "/api/v1/repos/anna/app/rules", { pattern: "release/*", require_change_request: true, block_force_push: true, block_deletion: false });
if (res.status !== 201) die(`adding release/* answered ${res.status}`);

// bob can read the rules, not change them, and has no Settings tab.
const bob = await signUp("Bob Mensah", "bob", "bob@lorx.test");
await bob.goto(`${SITE}/anna/app`);
if ((await bob.locator('.tabs a[href$="/app/settings/rules"]').count()) !== 0) fail("a reader sees the Settings tab");
await bob.goto(`${SITE}/anna/app/settings/rules`);
await bob.waitForSelector('[data-rule="release/*"]');
if ((await bob.locator("[data-add-rule], [data-save-rule], [data-del-rule]").count()) !== 0) fail("a reader sees editing controls");
if (!(await bob.locator('[data-rule="release/*"] .rh .r').innerText()).includes("can't be deleted")) fail("the summary leaves out that deletion is blocked");
await bob.click('[data-rule="release/*"] button.rh');
if (!(await bob.locator('[data-rule="release/*"] [role=switch]').first().isDisabled())) fail("a reader's switches are live");
// release/* has deletion off, but the server blocks it anyway while the others are on: say so.
const del = bob.locator('[data-rule="release/*"] [aria-label="Block deletion"]');
if ((await del.getAttribute("aria-checked")) !== "true") fail("deletion shows as allowed where the server blocks it");
ok("a reader sees the rules read-only, and no Settings tab");

await browser.close();
stop();
console.log(failed ? `\n${failed} failing (server log: ${join(dir, "api.log")})` : "\nBranch rules work end to end.");
process.exit(failed ? 1 : 0);
