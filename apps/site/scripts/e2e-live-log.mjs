// End to end against a real lorx-server and a real lorx-runner (HAL-2182): an open run page shows
// each log line within a second of the runner printing it, and the run's new status within a
// second of the job finishing, with no polling. A workflow prints `tick <ms>` (the machine's clock
// in ms) once a second; the page notes when each line appears and compares.
// Needs `cargo build -p lorx-server -p lorx-runner` and `bun run build` first.
//
//   node scripts/e2e-live-log.mjs
import { spawn, execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";

const ROOT = new URL("..", import.meta.url).pathname;
const REPO = join(ROOT, "../..");
// Where cargo put the binaries: CARGO_TARGET_DIR when set (worktrees share one), else the repo's.
const BIN = join(process.env.CARGO_TARGET_DIR ?? join(REPO, "target"), "debug");
const API_PORT = 4071, SITE_PORT = 4072;
const SITE = `http://localhost:${SITE_PORT}`;
const API = `http://127.0.0.1:${API_PORT}`;
const LIMIT_MS = 1000;
const dir = mkdtempSync(join(tmpdir(), "lorx-e2e-live-"));

const config = join(dir, "lorx.toml");
writeFileSync(
  config,
  `listen = "127.0.0.1:${API_PORT}"\npublic_url = "${API}"\nweb_url = "${SITE}"\n[auth]\nbreach_check = false\nproxy_hops = 1\n`,
);
const apiLog = join(dir, "api.log");
const api = spawn(join(BIN, "lorx"), ["serve", "--config", config, "--data", join(dir, "data")], {
  stdio: ["ignore", "pipe", "pipe"],
});
let logText = "";
api.stdout.on("data", (d) => (logText += d));
api.stderr.on("data", (d) => (logText += d));
const site = spawn("bunx", ["next", "start", "-p", String(SITE_PORT)], {
  cwd: ROOT,
  stdio: "ignore",
  env: { ...process.env, LORX_API_ORIGIN: API },
});
let runner = null;
const stop = () => {
  runner?.kill();
  api.kill();
  site.kill();
  writeFileSync(apiLog, logText);
};
const fail = (msg) => {
  console.error(`FAIL ${msg}\n  (server log: ${apiLog})`);
  stop();
  process.exit(1);
};
const step = (name) => console.log(`ok   ${name}`);
for (let i = 0; ; i++) {
  try {
    if ((await fetch(`${SITE}/api/v1/health`)).ok) break;
  } catch {}
  if (i > 120) fail("servers did not start");
  await new Promise((r) => setTimeout(r, 500));
}
const codeFor = async () => {
  for (let i = 0; i < 40; i++) {
    const m = [...logText.matchAll(/(\d{6}) is your Lorx code/g)].pop();
    if (m) return m[1];
    await new Promise((r) => setTimeout(r, 250));
  }
  fail("no code mailed");
};

const browser = await chromium.launch({ chromiumSandbox: true });
const page = await (await browser.newContext()).newPage();

// An account, through the site.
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
const code = await codeFor();
const boxes = await page.$$("[data-otp] input");
for (let i = 0; i < 6; i++) await boxes[i].fill(code[i]);
await page.click('[data-step="3"] button[type="submit"], [data-step="3"] .btn-dark');
await page.waitForURL(`${SITE}/dashboard`, { timeout: 10000 }).catch(() => fail(`after verifying, stayed on ${page.url()}`));
step("signed up as anna");

// A repository, a git token and a runner registration token, as the site's own client would ask.
const made = await page.evaluate(async () => {
  const token = (await (await fetch("/api/v1/auth/csrf", { credentials: "include" })).json()).token;
  const post = async (path, body) => {
    const r = await fetch(path, {
      method: "POST",
      credentials: "include",
      headers: { "content-type": "application/json", "x-csrf-token": token },
      body: JSON.stringify(body),
    });
    return [r.status, await r.json().catch(() => null)];
  };
  const repo = await post("/api/v1/repos", { name: "app", visibility: "private" });
  const git = await post("/api/v1/user/tokens", { name: "git", expires_in_days: 7, repo_scope: "all_mine", permissions: { code: "write" } });
  const reg = await post("/api/v1/user/runners/registration-token", {});
  return { repo: repo[0], git: git[1]?.secret, reg: reg[1]?.token };
});
if (made.repo !== 201 || !made.git || !made.reg) fail(`setup answered ${JSON.stringify({ repo: made.repo, git: !!made.git, reg: !!made.reg })}`);

// A workflow that prints its clock once a second.
const work = join(dir, "work");
mkdirSync(join(work, ".lorx/actions"), { recursive: true });
writeFileSync(
  join(work, ".lorx/actions/ci.yml"),
  'talk: for i in 1 2 3 4 5 6; do echo "tick $(date +%s%3N)"; sleep 1; done\n',
);
const git = (...args) => execFileSync("git", args, { cwd: work, stdio: "pipe" });
git("init", "-qb", "main");
git("add", "-A");
git("-c", "user.name=t", "-c", "user.email=t@lorx.test", "commit", "-qm", "ticks");
git("push", "-q", API.replace("http://", `http://x:${made.git}@`) + "/anna/app.git", "HEAD:main");
step("pushed a workflow that prints its clock every second");

// The run page, open before the runner takes the job.
await page.goto(`${SITE}/anna/app/actions/runs/1?job=talk&log=1`);
await page.waitForSelector('[data-od-id="job-log"], .empty, main');
await page.evaluate(() => {
  window.__seen = new Map();
  const note = () => {
    for (const m of document.body.innerText.matchAll(/tick (\d{13})/g)) {
      if (!window.__seen.has(m[1])) window.__seen.set(m[1], Date.now());
    }
  };
  new MutationObserver(note).observe(document.body, { subtree: true, childList: true, characterData: true });
  note();
});

// A real runner takes it.
const env = { ...process.env, LORX_RUNNER_CONFIG: join(dir, "runner.json"), LORX_RUNNER_DATA: join(dir, "runner-data"), GIT_TERMINAL_PROMPT: "0" };
execFileSync(join(BIN, "lorx-runner"), ["register", API, "--token", made.reg, "--name", "e2e"], { env, stdio: "pipe" });
runner = spawn(join(BIN, "lorx-runner"), ["run", "--once"], { env, stdio: ["ignore", "pipe", "pipe"] });
let finishedAt = 0;
let runnerOut = "";
runner.stdout.on("data", (d) => {
  runnerOut += d;
  if (!finishedAt && /talk: passed in/.test(runnerOut)) finishedAt = Date.now();
});
runner.stderr.on("data", (d) => (runnerOut += d));
const exited = new Promise((r) => runner.on("exit", r));

// The run's status on the page turns to passed: when, against the runner's report.
const passedAt = await page
  .waitForFunction(() => [...document.querySelectorAll("[role=img][aria-label]")].some((s) => /passed/i.test(s.getAttribute("aria-label") ?? "")), null, { timeout: 60000 })
  .then(() => Date.now())
  .catch(() => fail(`the page never showed the run as passed\n${runnerOut}`));
await exited;

// Every line the runner printed, and when the page showed it.
const seen = await page.evaluate(() => [...window.__seen.entries()].map(([stamp, at]) => [Number(stamp), at]));
if (seen.length !== 6) fail(`the page showed ${seen.length} of 6 lines`);
const lags = seen.map(([stamp, at]) => at - stamp);
console.log(`     line printed to line on the page (ms): ${lags.join(", ")}`);
// The first may have printed before the page's stream opened (a runner that started fast): it
// arrives with the catch-up read. Every later one must be live.
const live = lags.slice(1);
if (live.some((l) => l > LIMIT_MS)) fail(`a line took over ${LIMIT_MS} ms: ${lags.join(", ")}`);
step(`each line reached the open page within ${LIMIT_MS} ms (worst ${Math.max(...live)} ms)`);
const statusLag = passedAt - finishedAt;
console.log(`     job reported passed to the page showing it (ms): ${statusLag}`);
if (!finishedAt || statusLag > LIMIT_MS) fail(`the status took ${statusLag} ms`);
step(`the run's status reached the open page within ${LIMIT_MS} ms`);

await page.screenshot({ path: join(ROOT, "verify-out", "e2e-live-log.png"), fullPage: true }).catch(() => {});
await browser.close();
stop();
console.log("all live-log checks passed");
process.exit(0);
