// End-to-end check of the Actions pages (HAL-1727) against a real lorx-server and a real runner.
//
//   lorx serve --config lorx.toml                                  # a server, e.g. on :4090
//   LORX_API_ORIGIN=http://127.0.0.1:4090 bun run dev -p 4052      # the site against it
//   SITE=http://localhost:4052 LORX_E2E_USERNAME=… LORX_E2E_PASSWORD=… \
//   E2E_REPO=owner/name [LORX_RUNNER_TOKEN=lorx_rr_… LORX_HOST=http://127.0.0.1:4090] \
//   node scripts/e2e-actions.mjs
//
// The repository must have runs of a `ci` workflow that were queued with no runner online, whose
// jobs include one that fails and one that needs it; the script checks the pages while those
// runs wait, then (with a registration token) starts a runner in a private config directory and
// checks that the pages follow the runs live to their end: statuses, the job graph, the log, the
// problems of a workflow that could not be planned, re-run of the failed jobs, and cancel.
// Screenshots go to verify-out/. Exits non-zero on the first failed check.
import { chromium } from "playwright";
import { spawn } from "node:child_process";
import { mkdir, mkdtemp } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const SITE = (process.env.SITE ?? "http://localhost:4052").replace(/\/+$/, "");
const USER = process.env.LORX_E2E_USERNAME;
const PASSWORD = process.env.LORX_E2E_PASSWORD;
const REPO = process.env.E2E_REPO;
const RUNNER_TOKEN = process.env.LORX_RUNNER_TOKEN;
const HOST = process.env.LORX_HOST ?? "http://127.0.0.1:4090";
if (!USER || !PASSWORD || !REPO) {
  console.error("Set LORX_E2E_USERNAME, LORX_E2E_PASSWORD and E2E_REPO (owner/name).");
  process.exit(2);
}
const [OWNER, NAME] = REPO.split("/");
const OUT = join(new URL("..", import.meta.url).pathname, "verify-out");
await mkdir(OUT, { recursive: true });

let failures = 0;
// A runner this script starts must not outlive it, however it ends.
let runner = null;
// SIGTERM. An idle `bit runner run` notices signals only when its lease long-poll returns, so it
// can outlive this script by several seconds (HAL-1744); it does exit.
const stopRunner = () => {
  if (runner && runner.exitCode === null) runner.kill("SIGTERM");
};
process.on("exit", stopRunner);
process.on("uncaughtException", (e) => {
  console.error(e);
  stopRunner();
  process.exit(1);
});
const check = (ok, what) => {
  console.log(`${ok ? "ok  " : "FAIL"} ${what}`);
  if (!ok) failures++;
};

const browser = await chromium.launch({ chromiumSandbox: true });
const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
const page = await context.newPage();
const consoleErrors = [];
page.on("console", (m) => m.type() === "error" && consoleErrors.push(m.text()));
page.on("pageerror", (e) => consoleErrors.push(String(e)));
// caret "initial": Playwright otherwise injects caret-color into inputs, which React reports as a
// hydration mismatch when the screenshot lands while the page is still hydrating.
const shot = async (name) => {
  await page.waitForLoadState("networkidle").catch(() => {});
  await page.screenshot({ path: join(OUT, `e2e-actions-${name}.png`), fullPage: true, caret: "initial" });
};
const mainText = () => page.locator("main").innerText();

const call = (method, path, body) =>
  page.evaluate(
    async ({ method, path, body }) => {
      const h = {};
      if (!["GET", "HEAD"].includes(method)) {
        const t = await (await fetch("/api/v1/auth/csrf", { credentials: "include" })).json();
        h["x-csrf-token"] = t.token;
        if (body !== undefined) h["content-type"] = "application/json";
      }
      const r = await fetch(`/api/v1${path}`, { method, headers: h, credentials: "include", body: body === undefined ? undefined : JSON.stringify(body) });
      let json = null;
      try {
        json = await r.json();
      } catch {}
      return { status: r.status, json };
    },
    { method, path, body },
  );

const waitFor = async (what, fn, seconds = 90) => {
  const until = Date.now() + seconds * 1000;
  for (;;) {
    const v = await fn();
    if (v) return v;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 1000));
  }
};

// Sign in, through the API from the page (the cookie lands in the browser).
await page.goto(`${SITE}/`);
const signin = await call("POST", "/auth/signin", { username_or_email: USER, password: PASSWORD });
check(signin.status === 200, `signed in as ${USER}`);

const base = `${SITE}/${OWNER}/${NAME}/actions`;
const runs = async () => (await call("GET", `/repos/${OWNER}/${NAME}/runs?limit=100`)).json.items;

// 1. /actions: the design's dashboard across the account's repositories (HAL-1749).
const mine = (await call("GET", `/users/${USER}/repos?limit=100`)).json.items;
const homeRuns = (await runs()).slice(0, 50);
await page.goto(`${SITE}/actions`);
let text = await mainText();
check(!text.includes("lorx/lorx") && !text.includes("1,902"), "/actions shows none of the design's sample data");
check((await page.locator(".kpis .kpi").count()) === 4, "/actions has the four numbers");
check((await page.locator(".kpis .kpi .spark i").count()) === 28 && (await page.locator(".kpis .kpi .spark i.hi").count()) === 4, "each number has a 7-day sparkline, today highlighted");
check((await page.locator(".toolbar .seg2 [role=tab]").count()) === 5, "/actions has the status tabs");
check((await page.locator(".snav a", { hasText: NAME }).count()) === 1, `the sidebar lists ${NAME}`);
const homeRows = await page.locator("[data-run-row]").count();
check(homeRows === homeRuns.length, `/actions shows the latest runs (${homeRows})`);
check(text.includes(`${OWNER}/${NAME} · ${homeRuns[0].workflow} #${homeRuns[0].number}`), "each row names its repository");
const noRunRepos = mine.filter((r) => r.name !== NAME).length;
if (noRunRepos) {
  const summary = await page.locator("details.no-runs summary").innerText();
  check(summary.startsWith(`${noRunRepos} `) && !(await page.locator("details.no-runs").getAttribute("open")), `repositories without runs sit behind one collapsed line (${summary})`);
}
await shot("home");
await page.goto(`${SITE}/actions?status=error`);
check((await page.locator("[data-run-row]").count()) === homeRuns.filter((r) => r.status === "error").length, "/actions?status=error filters the rows");
await page.goto(`${SITE}/actions?repo=${OWNER}/${NAME}`);
check((await page.locator(".ph h1").innerText()) === NAME && !(await mainText()).includes(`${OWNER}/${NAME} · `), "?repo= narrows the page to one repository");
await page.goto(`${SITE}/actions?repo=${OWNER}/no-such-repository`);
check((await page.locator("[data-run-row]").count()) === 0 && (await mainText()).includes(`No runs for ${OWNER}/no-such-repository`), "a ?repo= that matches nothing says so, and shows no runs");

// 2. /run and /workflows redirect to /actions.
for (const flat of ["/run", "/workflows"]) {
  await page.goto(`${SITE}${flat}`);
  check(new URL(page.url()).pathname === "/actions", `${flat} redirects to /actions`);
}

// 3. The repository's runs, as the API has them.
let all = await runs();
await page.goto(base);
text = await mainText();
const rows = await page.locator("[data-run-row]").count();
check(rows === Math.min(all.length, 30), `the list shows the API's runs (${rows} rows for ${all.length})`);
for (const r of all.slice(0, 5)) check(text.includes(`${r.workflow} #${r.number}`), `row for ${r.workflow} #${r.number}`);
check(!text.includes("feat/dag-limit") && !text.includes("Runs this week\n214"), "no sample runs or sample numbers");
const older = await page.getByRole("link", { name: "Older runs" }).count();
check(older === (all.length > 30 ? 1 : 0), `"Older runs" shows only when there are more (${all.length} runs)`);
if (older) {
  await page.getByRole("link", { name: "Older runs" }).click();
  await page.waitForURL(/before=/);
  const rest = await page.locator("[data-run-row]").count();
  check(rest === Math.min(30, all.length - 30), `the older page has the next ${rest} runs`);
  await page.goto(base);
}
// Runs queued for over two minutes with no runner: the page says so, and what to do.
const stuck = all.filter((r) => r.status === "queued" && Date.now() - Date.parse(r.created_at) > 120_000);
check(!stuck.length || /waiting for a runner/.test(text), `the list explains runs stuck in the queue (${stuck.length})`);
await shot("list");

// 4. Filters: by workflow and by status, from links.
const wfs = [...new Set(all.map((r) => r.workflow))];
await page.goto(`${base}?workflow=${encodeURIComponent(wfs[0])}`);
const wfRows = await page.locator("[data-run-row]").count();
check(wfRows === all.filter((r) => r.workflow === wfs[0]).length, `?workflow=${wfs[0]} shows only its runs`);
await page.goto(`${base}?status=error`);
const errRows = await page.locator("[data-run-row]").count();
check(errRows === all.filter((r) => r.status === "error").length, `?status=error shows ${errRows} runs`);
for (const trig of [...new Set(all.map((r) => r.trigger))]) {
  await page.goto(`${base}?trigger=${trig}`);
  const n = await page.locator("[data-run-row]").count();
  check(n === Math.min(30, all.filter((r) => r.trigger === trig).length), `?trigger=${trig} shows only those runs (${n})`);
}
// The text box filters the rows on the page.
await page.goto(base);
const pick = wfs[wfs.length - 1];
await page.locator(".toolbar .search input").fill(pick);
const want = all.slice(0, 30).filter((r) => r.workflow === pick).length;
const visible = await page.locator("[data-run-row]:visible").count();
check(visible === want && visible < rows, `the text filter narrows the rows to ${pick} (${visible} of ${rows})`);

// 5. A run that could not be planned shows its problems with file and line.
const broken = all.find((r) => r.status === "error");
if (broken) {
  await page.goto(`${base}/runs/${broken.number}`);
  text = await mainText();
  check(text.includes("Workflow error"), `run #${broken.number} says Workflow error`);
  const p = broken.problems[0];
  check(!!p && text.includes(p.message) && text.includes(`:${p.line}`), "its problem is shown with its line");
  await shot("run-error");
}

// 6. The workflows page lists each file with its source.
await page.goto(`${base}/workflows`);
text = await mainText();
for (const w of wfs) check(text.includes(w), `workflows page lists ${w}`);
check((await page.locator(".wf-src .ln").count()) > 5, "workflow sources are shown with line numbers");
await shot("workflows");

// 7. The CI run while queued: the graph shows the planner's levels, and the log says why it waits.
const ci = all.find((r) => r.workflow === "ci" && r.status !== "error");
check(!!ci, "there is a planned ci run");
const detail = (await call("GET", `/repos/${OWNER}/${NAME}/runs/${ci.number}`)).json;
await page.goto(`${base}/runs/${ci.number}`);
check((await page.locator(".graph .job").count()) === detail.jobs.length, `the graph has all ${detail.jobs.length} jobs`);
check((await page.locator(".graph .gcol").count()) === new Set(detail.jobs.map((j) => j.level)).size, "one column per level");
if (ci.status === "queued") {
  text = await mainText();
  check(/waiting for a runner|Queued/i.test(text), "a queued run says it is waiting");
  await shot("run-queued");
}

if (RUNNER_TOKEN) {
  // 8. A runner comes online in a private config directory and takes the jobs.
  const home = await mkdtemp(join(tmpdir(), "lorx-e2e-runner-"));
  const env = { ...process.env, XDG_CONFIG_HOME: join(home, "config"), XDG_DATA_HOME: join(home, "data"), XDG_CACHE_HOME: join(home, "cache"), LORX_RUNNER_TOKEN: RUNNER_TOKEN };
  const reg = spawn("bit", ["runner", "register", HOST, "--name", "e2e-runner"], { env, stdio: ["ignore", "ignore", "inherit"] });
  check((await new Promise((r) => reg.on("exit", r))) === 0, "runner registered");
  runner = spawn("bit", ["runner", "run"], { env, stdio: ["ignore", "ignore", "ignore"] });

  // The list and the run page follow the run without a reload.
  await page.goto(`${base}/runs/${ci.number}?job=build`);
  await waitFor("build to start", async () => (await page.locator(".graph .job[data-job='build'] .tm").innerText()) !== "queued" && (await page.locator(".graph .job[data-job='build'] .tm").innerText()) !== "waiting");
  await waitFor("log lines of build while it runs", async () => (await page.locator(".log .lline").allInnerTexts()).some((t) => t.includes("Compiling crate-")), 60);
  check(true, "the build log streams while the job runs");
  await shot("run-live");
  // Switching jobs while build's log is being read must show only the new job's lines.
  await page.locator(".graph .job[data-job='lint']").click();
  await waitFor("lint's log", async () => (await page.locator(".log").innerText()).includes("lint passed"), 20);
  await page.waitForTimeout(3500);
  check(!(await page.locator(".log").innerText()).includes("Compiling crate-"), "switching jobs mid-read keeps the other job's lines out");
  await page.goto(`${base}/runs/${ci.number}?job=build`);
  await waitFor("the run to finish", async () => /Failed|Passed/.test(await page.locator(".summary").innerText()), 120);
  text = await mainText();
  check(text.includes("Failed"), "the run finishes Failed (test fails)");
  await page.goto(`${base}/runs/${ci.number}?job=test`);
  await waitFor("the test log", async () => (await page.locator(".log").innerText()).includes("error: 1 test failed"), 30);
  check(true, "the failing job's log shows the failure, opened on its step");
  // Watching a job through its end must not duplicate its log (polls racing a re-render).
  const stepNames = await page.locator(".log .lstep > button span:not(.tm)").allInnerTexts();
  const lineNos = await page.locator(".log .lline .n").allInnerTexts();
  check(new Set(stepNames).size === stepNames.length && new Set(lineNos).size === lineNos.length, `each step and line appears once (${stepNames.join(", ")})`);
  const pkg = await page.locator(".graph .job[data-job='package'] .tm").innerText();
  check(/not run/i.test(pkg), `package did not run (${pkg})`);
  await shot("run-failed");

  // Re-run failed jobs: a second attempt, only for test and what needs it.
  await page.getByRole("button", { name: "Re-run failed jobs" }).click();
  await waitFor("attempt 2", async () => (await mainText()).includes("attempt 2"), 30);
  const again = (await call("GET", `/repos/${OWNER}/${NAME}/runs/${ci.number}`)).json;
  const lint = again.jobs.find((j) => j.key === "lint");
  check(again.attempt === 2 && lint.attempt === 1, "re-run failed kept lint's first attempt and re-ran the rest");
  await waitFor("attempt 2 to finish", async () => /Failed|Passed/.test(await page.locator(".summary").innerText()), 120);

  // Cancel: start a run by hand, cancel it from the page.
  // From the ci filter, the button starts ci alone (its build takes ~12s: time to cancel it).
  await page.goto(`${base}?workflow=ci`);
  await page.getByRole("button", { name: "Run ci on main" }).click();
  await page.waitForURL(/\/actions\/runs\/\d+/, { timeout: 20000 });
  check(true, `Run on main opened ${new URL(page.url()).pathname}`);
  await page.getByRole("button", { name: "Cancel run" }).click();
  await waitFor("cancelled", async () => (await page.locator(".summary").innerText()).includes("Cancelled"), 60);
  check(true, "cancel from the page cancels the run");
  await shot("run-cancelled");

  await page.goto(base);
  all = await runs();
  text = await mainText();
  check(text.includes("Pass rate") && !/waiting for a runner/.test(text), "with the runner online, nothing is left waiting");
  await shot("list-after");
  stopRunner();
}

check(consoleErrors.length === 0, `no console errors${consoleErrors.length ? `: ${consoleErrors.slice(0, 3).join(" | ")}` : ""}`);
await browser.close();
console.log(failures ? `${failures} check(s) failed` : "all checks passed");
process.exit(failures ? 1 : 0);
