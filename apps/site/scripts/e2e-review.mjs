// End to end against a real lorx-server and a real runner (HAL-2270): Lorx Review's pages show
// exactly what the engine reported. anna pushes a repository whose CI runs `bit review --ci`,
// then a branch that changes a public function, logs a token and builds SQL with format!, and
// opens a change request from it. The runner reviews both pushes; the checks:
//
//   - the run page shows the review job's findings in place of its log, the same findings (rule,
//     place, severity) `bit review --json` prints for the same two commits, and its raw log on ask;
//   - the first push, with nothing before it, says there was nothing to review;
//   - the change request's Review tab has the same findings, the matrix, the fact changes others
//     can see, the walkthrough, the CI run on its head and the review effort;
//   - the rules page lists the engine's whole catalog;
//   - each finding opens, with its evidence, and the filters narrow the list;
//   - at 390 px nothing scrolls sideways.
//
// Needs `cargo build -p lorx-server -p bit` and `bun run build` first. Screenshots go to
// verify-out/.
//
//   node scripts/e2e-review.mjs
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";

const ROOT = new URL("..", import.meta.url).pathname;
const REPO = join(ROOT, "../..");
const BIN = join(REPO, "target/debug");
const API_PORT = 4081, SITE_PORT = 4082;
const API = `http://127.0.0.1:${API_PORT}`;
const SITE = `http://localhost:${SITE_PORT}`;
const OUT = join(ROOT, "verify-out");
mkdirSync(OUT, { recursive: true });
const dir = mkdtempSync(join(tmpdir(), "lorx-e2e-review-"));

const config = join(dir, "lorx.toml");
writeFileSync(
  config,
  `listen = "127.0.0.1:${API_PORT}"\npublic_url = "${API}"\nweb_url = "${SITE}"\n[auth]\nbreach_check = false\nproxy_hops = 1\nstep_up_grace_secs = 300\n`,
);
const api = spawn(join(BIN, "lorx"), ["serve", "--config", config, "--data", join(dir, "data")], { stdio: ["ignore", "pipe", "pipe"] });
let log = "";
api.stdout.on("data", (d) => (log += d));
api.stderr.on("data", (d) => (log += d));
const site = spawn("bunx", ["next", "start", "-p", String(SITE_PORT)], {
  cwd: ROOT,
  stdio: "ignore",
  env: { ...process.env, LORX_API_ORIGIN: API },
});
let runner = null;
let failed = 0;
const stop = () => {
  if (runner && runner.exitCode === null) runner.kill("SIGTERM");
  api.kill();
  site.kill();
  writeFileSync(join(dir, "api.log"), log);
};
const ok = (m) => console.log(`ok   ${m}`);
const fail = (m) => {
  failed++;
  console.log(`FAIL ${m}`);
};
const check = (cond, m) => (cond ? ok(m) : fail(m));
const die = (m) => {
  console.log(`FAIL ${m}\n  (server log: ${join(dir, "api.log")})`);
  stop();
  process.exit(1);
};
process.on("uncaughtException", (e) => die(e.stack ?? String(e)));
process.on("unhandledRejection", (e) => die(e?.stack ?? String(e)));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
for (let i = 0; ; i++) {
  try {
    if ((await fetch(`${SITE}/api/v1/health`)).ok) break;
  } catch {}
  if (i > 120) die("servers did not start");
  await sleep(500);
}

// ── anna signs up (the code comes from the server's mail log) ──
const PASSWORD = "a sensible passphrase";
const codeFor = async (email) => {
  for (let i = 0; i < 40; i++) {
    const plain = log.replace(/\x1b\[[0-9;]*m/g, "");
    const m = [...plain.matchAll(new RegExp(`to=${email.replace(/[.@]/g, "\\$&")}[^\\n]*?(\\d{6}) is your Lorx code`, "g"))].pop();
    if (m) return m[1];
    await sleep(250);
  }
  die(`no code mailed to ${email}`);
};
const browser = await chromium.launch({ chromiumSandbox: true });
const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
const page = await context.newPage();
const pageErrors = [];
page.on("pageerror", (e) => pageErrors.push(String(e)));
page.on("console", (m) => m.type() === "error" && pageErrors.push(m.text()));
await page.goto(`${SITE}/register`);
await page.waitForSelector('#main[data-behaviors="ready"]');
await page.fill("#r-first", "Anna Okafor");
await page.fill("#r-last", "anna");
await page.fill("#r-email", "anna@lorx.test");
await page.fill("#r-pw", PASSWORD);
await page.check('input[type="checkbox"][required]');
await page.click('[data-step="1"] button[type="submit"]');
await page.click('[data-step="2"] button[type="submit"]');
await page.waitForSelector('[data-step="3"]:not([hidden])');
const code = await codeFor("anna@lorx.test");
const boxes = await page.$$("[data-otp] input");
for (let i = 0; i < 6; i++) await boxes[i].fill(code[i]);
await page.click('[data-step="3"] button[type="submit"]');
await page.waitForURL(`${SITE}/dashboard`, { timeout: 15000 }).catch(() => die("anna did not reach the dashboard"));

const call = (method, path, body, headers = {}) =>
  page.evaluate(
    async ([method, path, body, headers]) => {
      const { token } = await (await fetch("/api/v1/auth/csrf")).json();
      const r = await fetch(path, { method, headers: { "content-type": "application/json", "x-csrf-token": token, ...headers }, body: body ? JSON.stringify(body) : undefined });
      return { status: r.status, body: await r.json().catch(() => null) };
    },
    [method, path, body, headers],
  );
const confirmed = async (method, path, body) => {
  const su = await call("POST", "/api/v1/auth/step-up", { password: PASSWORD });
  if (su.status !== 200) die(`step-up answered ${su.status}`);
  return call(method, path, body, { "x-lorx-step-up": su.body.step_up_id });
};

let res = await call("POST", "/api/v1/repos", { name: "shop", visibility: "public" });
if (res.status !== 201) die(`creating the repository answered ${res.status}`);
res = await confirmed("POST", "/api/v1/user/tokens", { name: "git", expires_in_days: 7, repo_scope: "all_mine", permissions: { code: "write" } });
if (res.status !== 201) die(`creating a token answered ${res.status}`);
const remote = `http://anna:${res.body.secret}@127.0.0.1:${API_PORT}/anna/shop.git`;
res = await confirmed("POST", "/api/v1/repos/anna/shop/runners/registration-token");
if (res.status !== 201) die(`a runner registration token answered ${res.status}`);
const runnerToken = res.body.token;
ok("anna signs up, with a repository, a push token and a runner token");

// ── the repository: CI that reviews, then a branch with three kinds of finding ──
const work = join(dir, "work");
mkdirSync(join(work, "src"), { recursive: true });
mkdirSync(join(work, ".lorx/actions"), { recursive: true });
const git = (...a) => execFileSync("git", ["-C", work, "-c", "user.name=anna", "-c", "user.email=anna@lorx.test", "-c", "commit.gpgsign=false", ...a], { stdio: "pipe" }).toString().trim();
git("init", "-q", "-b", "main");
writeFileSync(join(work, "Cargo.toml"), `[package]\nname = "shop"\nversion = "0.1.0"\nedition = "2021"\n`);
writeFileSync(join(work, ".lorx/actions/ci.yml"), "review: bit review --ci --fail-on high\n");
writeFileSync(join(work, "src/lib.rs"), "pub mod db;\n\n/// What an order costs, in cents.\npub fn charge(amount: u64) -> u64 {\n    amount\n}\n");
writeFileSync(join(work, "src/db.rs"), "pub async fn by_id(db: &Db, id: i64) {\n    db.query(\"SELECT * FROM users WHERE id = $1\", &[&id]).await;\n}\n");
git("add", "-A");
git("commit", "-q", "-m", "shop: charge and the user lookup");
const base = git("rev-parse", "HEAD");
git("push", "-q", remote, "main");
git("checkout", "-q", "-b", "feat/currency");
writeFileSync(join(work, "src/lib.rs"), "pub mod db;\npub mod lease;\n\n/// What an order costs, in cents of `currency`.\npub fn charge(amount: u64, currency: &str) -> u64 {\n    let _ = currency;\n    amount\n}\n");
writeFileSync(join(work, "src/lease.rs"), "pub fn lease(job: &Job, token: &str) {\n    tracing::info!(\"leased job {} with token {token}\", job.id);\n}\n");
writeFileSync(join(work, "src/db.rs"), "pub async fn by_id(db: &Db, id: i64) {\n    db.query(\"SELECT * FROM users WHERE id = $1\", &[&id]).await;\n}\n\npub async fn by_email(db: &Db, email: &str) {\n    let sql = format!(\"SELECT * FROM users WHERE email = '{}'\", email);\n    db.execute(&sql).await;\n}\n");
git("add", "-A");
git("commit", "-q", "-m", "shop: charge in a currency, lease logging, lookup by email");
const head = git("rev-parse", "HEAD");
git("push", "-q", remote, "feat/currency");
res = await call("POST", "/api/v1/repos/anna/shop/crs", { title: "Charge in a currency", head: "feat/currency", body: "Adds a currency to charge()." });
if (res.status !== 201) die(`opening the change request answered ${res.status}`);
const cr = res.body.number;
ok(`pushed main and feat/currency, opened #${cr}`);

// What the engine says about these two commits, from the CLI the job runs.
const expected = JSON.parse(
  execFileSync(join(BIN, "bit"), ["review", "--ci", "--json"], { cwd: work, env: { ...process.env, LORX_BASE: base, LORX_HEAD: head } }).toString(),
);
// As the pages write a place: path:line, or the path alone for a finding about the whole file.
const want = expected.findings.map((f) => `${f.severity} ${f.rule} ${f.at.path}${f.at.line ? `:${f.at.line}` : ""}`).sort();
check(want.length >= 3, `bit review finds ${want.length} findings: ${want.join("; ")}`);

// ── a runner takes the jobs, with this build's bit first on PATH ──
const rhome = join(dir, "runner");
const renv = { ...process.env, PATH: `${BIN}:${process.env.PATH}`, XDG_CONFIG_HOME: join(rhome, "config"), XDG_DATA_HOME: join(rhome, "data"), XDG_CACHE_HOME: join(rhome, "cache"), LORX_RUNNER_TOKEN: runnerToken };
const reg = spawn(join(BIN, "bit"), ["runner", "register", API, "--name", "e2e-review"], { env: renv, stdio: ["ignore", "ignore", "inherit"] });
check((await new Promise((r) => reg.on("exit", r))) === 0, "runner registered");
runner = spawn(join(BIN, "bit"), ["runner", "run", "--slots", "2", "--disk-min-free", "1G"], { env: renv, stdio: ["ignore", "ignore", "ignore"] });

const runs = async () => (await call("GET", "/api/v1/repos/anna/shop/runs?limit=10")).body?.items ?? [];
let all = [];
for (let i = 0; i < 240; i++) {
  all = await runs();
  if (all.length >= 2 && all.every((r) => !["queued", "running", "waiting"].includes(r.status))) break;
  await sleep(1000);
}
const onMain = all.find((r) => r.commit === base);
const onHead = all.find((r) => r.commit === head);
check(!!onMain && !!onHead, `both pushes ran (${all.map((r) => `#${r.number} ${r.status}`).join(", ")})`);
check(onHead?.base === base, "the branch's run has main's commit as its base");
check(onHead?.status === "failed", `the branch's review failed on its high findings (${onHead?.status})`);

const hscroll = () => page.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth + 1);
const shot = async (name) => {
  await page.waitForLoadState("networkidle").catch(() => {});
  await page.screenshot({ path: join(OUT, `e2e-review-${name}.png`), fullPage: true, caret: "initial" });
};
const shownFindings = async (scope) =>
  (
    await page.locator(`${scope} .rf-item`).evaluateAll((items) =>
      items.map((el) => {
        const sev = el.querySelector(".rf-row .rf-sev")?.className.replace("rf-sev", "").trim();
        const rule = el.querySelector(".rf-row .meta code")?.textContent;
        const loc = el.querySelector(".rf-row .loc")?.textContent;
        return `${sev} ${rule} ${loc}`;
      }),
    )
  ).sort();

// ── 1. the run page: findings in place of the log ──
await page.goto(`${SITE}/anna/shop/actions/runs/${onHead.number}?job=review`);
await page.waitForSelector(".rf-panel");
const got = await shownFindings(".rf-panel");
check(JSON.stringify(got) === JSON.stringify(want), `the run page shows bit review's findings (${got.length})`);
const cellText = async () => (await page.locator(".sumrow > div").last().innerText()).replace(/\s+/g, " ").replace(/^review/i, "Review");
const reviewCell = await cellText();
check(reviewCell === `Review ${want.length} findings · ${want.filter((w) => w.startsWith("high ")).length} high`, `the run summary has a Review cell: "${reviewCell}"`);
const sum = await page.locator(".rf-sum").innerText();
check(sum.includes(`${want.length} findings`) && sum.includes(base.slice(0, 7)), `the summary counts them against the base: "${sum.replace(/\s+/g, " ")}"`);
check((await page.locator(".rf-detail:not([hidden])").count()) === 1, "the first finding starts open");
await page.locator(".rf-row").nth(1).click();
check((await page.locator(".rf-row").nth(1).getAttribute("aria-expanded")) === "true", "a finding opens on click, aria-expanded follows");
check((await page.locator(".rf-detail:not([hidden]) .rf-ev, .rf-detail:not([hidden]) .rf-bc").count()) >= 1, "an open finding shows its evidence");
await shot("run-findings");
const cats = await page.locator('.rf-filters [aria-label="Filter by category"] button').count();
if (cats > 2) {
  await page.locator('.rf-filters [aria-label="Filter by category"] button').nth(1).click();
  const narrowed = await page.locator(".rf-panel .rf-item").count();
  check(narrowed > 0 && narrowed < want.length, `a category filter narrows the list (${narrowed} of ${want.length})`);
}
await page.click("text=Raw log");
await page.waitForSelector('[data-od-id="job-log"] .cl');
const raw = await page.locator('[data-od-id="job-log"]').innerText();
check(/finding/i.test(raw), `Raw log shows the job's own output (${raw.slice(0, 120).replace(/\s+/g, " ")})`);

// The first push had nothing before it.
await page.goto(`${SITE}/anna/shop/actions/runs/${onMain.number}?job=review`);
await page.waitForSelector("text=Nothing to review");
ok("the first push says there was nothing to review");
check((await cellText()) === "Review Nothing to review", "and its Review cell says so too");

// ── 2. the change request's Review tab ──
await page.goto(`${SITE}/anna/shop/cr/${cr}#review`);
await page.waitForSelector("#p-review:not([hidden]) .cx-numbers");
const tab = await page.locator("#p-review").innerText();
const crGot = await shownFindings("#p-review");
check(JSON.stringify(crGot) === JSON.stringify(want), "the Review tab shows the same findings");
check((await page.locator("#p-review .cx-matrix").count()) === 1, "with the category by severity matrix");
check(/charge/.test(tab) && /Public API/.test(tab), "what others can see names the changed public function");
check(/Walkthrough/.test(tab) && /Review effort/.test(tab), "the walkthrough and review effort are there");
check(tab.includes(`ci #${onHead.number}`) && /Failed/.test(tab), "the CI run on the head shows, failed");
const cell = page.locator("#p-review .cx-matrix button").first();
const n = Number(await cell.innerText());
await cell.click();
check((await page.locator("#p-review .rf-item").count()) === n, `a matrix cell filters to its ${n} finding(s)`);
await cell.click();
await shot("cr-review");

// ── 2b. the merge gate (HAL-1504): a rule on main blocks on high findings ──
res = await confirmed("POST", "/api/v1/repos/anna/shop/rules", { pattern: "main", review_block_at: "high" });
check(res.status === 201 && res.body?.review_block_at === "high", `a rule on main blocks on high findings (${res.status})`);
await page.goto(`${SITE}/anna/shop/cr/${cr}`);
await page.waitForSelector('.cr-side [data-gate="review"]');
const gateText = await page.locator('.cr-side [data-gate="review"]').innerText();
check(/no-secrets-in-logs/.test(gateText) && /src\/lease\.rs:2/.test(gateText), "the merge box names the finding that blocks it");
check(await page.locator(".cr-side [data-merge]").isDisabled(), "and the merge button is off");
await shot("cr-gate");
res = await call("POST", `/api/v1/repos/anna/shop/crs/${cr}/merge`, { method: "merge" });
check(res.status === 409 && res.body?.error?.code === "checks", `the server refuses the merge too (${res.status} ${res.body?.error?.code})`);
await page.goto(`${SITE}/anna/shop/settings/rules`);
check((await page.locator('[data-rule="main"] [data-review-block-at]').inputValue()) === "high", "the rules page shows the review's level");

// ── 3. the rules page: the engine's catalog ──
const catalog = (await call("GET", "/api/v1/review/rules")).body;
await page.goto(`${SITE}/anna/shop/review/rules`);
await page.waitForSelector(".rules-t");
check((await page.locator(".rules-t tbody tr").count()) === catalog.length, `the rules page lists all ${catalog.length} rules`);
for (const f of expected.findings) check((await page.locator(`.rules-t tr[id="${f.rule}"]`).count()) === 1, `the catalog has ${f.rule}`);
await shot("rules");

// ── 4. phone width (the app is light only) ──
for (const scheme of ["light"]) {
  await page.emulateMedia({ colorScheme: scheme });
  await page.setViewportSize({ width: 390, height: 860 });
  for (const [name, path] of [
    ["run", `/anna/shop/actions/runs/${onHead.number}?job=review`],
    ["cr", `/anna/shop/cr/${cr}#review`],
    ["rules", "/anna/shop/review/rules"],
  ]) {
    await page.goto(`${SITE}${path}`);
    await page.waitForLoadState("networkidle").catch(() => {});
    check(!(await hscroll()), `${name} at 390 px, ${scheme}: no sideways scroll`);
    if (name !== "rules") {
      // A finding's message gets the row's width on a phone, not a sliver beside its place.
      const w = await page.locator(".rf-row .rf-msg").first().evaluate((el) => el.getBoundingClientRect().width);
      check(w > 250, `${name} at 390 px, ${scheme}: a finding's message is ${Math.round(w)} px wide`);
    } else {
      const seen = await page.locator(".rules-t td.num").evaluateAll((els) => els.filter((e) => e.getBoundingClientRect().width > 0).length);
      check(seen === catalog.length, `rules at 390 px, ${scheme}: every rule shows its severity (${seen})`);
    }
    await page.screenshot({ path: join(OUT, `e2e-review-${name}-390-${scheme}.png`), fullPage: true, caret: "initial" });
  }
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(`${SITE}/anna/shop/cr/${cr}#review`);
  await page.waitForLoadState("networkidle").catch(() => {});
  await page.screenshot({ path: join(OUT, `e2e-review-cr-1440-${scheme}.png`), fullPage: true, caret: "initial" });
}

// 404s for icons, and the 409 the gate check asks for on purpose.
const errs = pageErrors.filter((e) => !/favicon|Failed to load resource: the server responded with a status of 40[49]/.test(e));
check(errs.length === 0, `no page errors${errs.length ? `: ${errs.slice(0, 3).join(" | ")}` : ""}`);

await browser.close();
stop();
console.log(failed ? `${failed} check(s) failed` : "all checks passed");
process.exit(failed ? 1 : 0);
