// End to end against a real lorx-server (HAL-1638): a repository home with no README says so;
// its owner writes one in place and it renders; a README that can't be shown links to the file
// rather than vanishing; someone who can't push sees the notice without the button; and a
// protected branch refuses the write with the rule's own words.
// Needs `cargo build -p lorx-server` (or LORX_BIN) and `bun run build` first.
//
//   node scripts/e2e-readme.mjs
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";

const ROOT = new URL("..", import.meta.url).pathname;
const REPO = join(ROOT, "../..");
const LORX = process.env.LORX_BIN ?? join(REPO, "target/debug/lorx");
const API_PORT = 4081, SITE_PORT = 4082;
const SITE = `http://localhost:${SITE_PORT}`;
const dir = mkdtempSync(join(tmpdir(), "lorx-e2e-readme-"));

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

const anna = await signUp("Anna Okafor", "anna", "anna@lorx.test");
const repo = async (name) => {
  const r = await call(anna, "POST", "/api/v1/repos", { name, visibility: "public", init_readme: false });
  if (r.status !== 201) die(`creating ${name} answered ${r.status}`);
};
const put = (name, body) => call(anna, "PUT", `/api/v1/repos/anna/${name}/contents`, body);
await repo("notes");
let res = await put("notes", { path: "src/main.txt", content: "hello\n" });
if (res.status !== 201) die(`the first file answered ${res.status}: ${JSON.stringify(res.body)}`);
ok("a repository with a file and no README");

// 1. The owner: "No README", and writing one in place.
await anna.goto(`${SITE}/anna/notes`);
await anna.waitForSelector("[data-no-readme-box]");
if ((await anna.locator("[data-no-readme]").count()) !== 1) fail("the About panel doesn't say No README");
await anna.click("[data-add-readme]");
const seeded = await anna.inputValue("#readme-text");
if (!seeded.startsWith("# notes")) fail(`the README isn't seeded with the name: ${JSON.stringify(seeded)}`);
await anna.fill("#readme-text", "# notes\n\nWhere I keep things.\n");
await anna.click("[data-commit-readme]");
await anna.waitForSelector("[data-readme] .prose h1", { timeout: 15000 }).catch(() => fail("the new README didn't render"));
if ((await anna.locator("[data-no-readme-box]").count()) !== 0) fail("the No README box stayed");
res = await call(anna, "GET", "/api/v1/repos/anna/notes/blob?path=README.md");
if (res.body?.text !== "# notes\n\nWhere I keep things.\n") fail(`the server holds ${JSON.stringify(res.body?.text)}`);
res = await call(anna, "GET", "/api/v1/repos/anna/notes/commits?limit=1");
if (res.body?.items?.[0]?.summary !== "Add a README") fail(`the commit is ${JSON.stringify(res.body?.items?.[0]?.summary)}`);
ok("the owner sees No README, writes one in place, and it renders as the commit \"Add a README\"");

// 2. A README that can't be shown still shows where it is.
await repo("bin");
res = await put("bin", { path: "README.md", content: "AAEC/w==", encoding: "base64" });
if (res.status !== 201) die(`the binary README answered ${res.status}`);
await anna.goto(`${SITE}/anna/bin`);
await anna.waitForSelector("[data-readme-unshown]").catch(() => fail("an unshowable README vanished"));
if ((await anna.locator("[data-no-readme-box], [data-no-readme]").count()) !== 0) fail("an unshowable README is called missing");
ok("a README that can't be shown links to the file, and isn't called missing");

// 3. A protected main refuses the write, in the rule's words.
await repo("locked");
await put("locked", { path: "a.txt", content: "a\n" });
res = await confirmed(anna, "POST", "/api/v1/repos/anna/locked/rules", { pattern: "main", require_change_request: true, block_force_push: true, block_deletion: true });
if (res.status !== 201) die(`the rule answered ${res.status}`);
await anna.goto(`${SITE}/anna/locked`);
await anna.waitForSelector('#main[data-behaviors="ready"]');
await anna.click("[data-add-readme]");
await anna.click("[data-commit-readme]");
const err = await anna.waitForSelector("[data-readme-error]", { timeout: 10000 }).then((e) => e.innerText(), () => "");
const wrote = (await call(anna, "GET", "/api/v1/repos/anna/locked/blob?path=README.md")).status;
if (wrote !== 404) fail(`a protected main took the README (blob answered ${wrote})`);
if (!/protected/.test(err)) fail(`a protected main didn't refuse in place: ${JSON.stringify(err)}; page: ${(await anna.locator("main").innerText()).slice(0, 400)}`);
else ok(`a protected main refuses: ${err}`);

// 4. Someone who can't push sees the notice, not the button.
const bob = await signUp("Bob Mensah", "bob", "bob@lorx.test");
await repo("plain");
await put("plain", { path: "x.txt", content: "x\n" });
await bob.goto(`${SITE}/anna/plain`);
await bob.waitForSelector("[data-no-readme-box]");
if ((await bob.locator("[data-add-readme]").count()) !== 0) fail("someone who can't push is offered Add a README");
else ok("a reader sees the notice without the button");

await browser.close();
stop();
console.log(failed ? `\n${failed} failing (server log: ${join(dir, "api.log")})` : "\nREADMEs work end to end.");
process.exit(failed ? 1 : 0);
