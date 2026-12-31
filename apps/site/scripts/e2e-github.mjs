// Connecting GitHub in a browser, against a real lorx-server and the mock GitHub:
//
//   cargo build -p lorx-testkit --example connect_github
//   node scripts/e2e-github.mjs            # starts the server and the site itself
//
// Covers a phone and a laptop: connect, choose, run on Lorx, a name already in use, the app
// suspended on GitHub, a forged return, and an account with no GitHub linked. Checks that no
// page scrolls sideways. Screenshots go to verify-out/github/. Exits non-zero on a failure.
import { spawn } from "node:child_process";
import { mkdir } from "node:fs/promises";
import { createInterface } from "node:readline";
import { join } from "node:path";
import { chromium } from "playwright";

const ROOT = new URL("../../..", import.meta.url).pathname;
const PORT = process.env.PORT ?? "4052";
const SITE = `http://localhost:${PORT}`;
const TARGET = process.env.CARGO_TARGET_DIR ?? join(ROOT, "target");
const OUT = join(ROOT, "apps/site/verify-out/github");
await mkdir(OUT, { recursive: true });

const children = [];
const stop = () => children.forEach((c) => c.kill("SIGTERM"));
process.on("exit", stop);
for (const s of ["SIGINT", "SIGTERM"]) process.on(s, () => process.exit(1));
let failures = 0;
const check = (ok, what) => {
  console.log(`${ok ? "ok  " : "FAIL"} ${what}`);
  if (!ok) failures++;
};

const server = spawn(join(TARGET, "debug/examples/connect_github"), [SITE], { stdio: ["pipe", "pipe", "inherit"] });
children.push(server);
const lines = createInterface({ input: server.stdout })[Symbol.asyncIterator]();
const said = async (want) => {
  for (;;) {
    const { value, done } = await lines.next();
    if (done) throw new Error("the server stopped");
    if (want(value)) return value;
  }
};
// lorx-testkit's TEST_PASSWORD, for accounts that exist only while this runs.
const password = "a sensible passphrase";
const { api, installation } = JSON.parse(await said((l) => l.startsWith("{")));
const github = async (state) => {
  server.stdin.write(`${state}\n`);
  await said((l) => l === "done");
};
const site = spawn("node_modules/.bin/next", ["dev", "-p", PORT], { cwd: join(ROOT, "apps/site"), env: { ...process.env, LORX_API_ORIGIN: api, NEXT_TELEMETRY_DISABLED: "1" }, stdio: "ignore" });
children.push(site);
for (let i = 0; ; i++) {
  if (await fetch(`${SITE}/api/v1/health`).then((r) => r.ok, () => false)) break;
  if (i > 90) throw new Error("the site did not start");
  await new Promise((r) => setTimeout(r, 1000));
}

const browser = await chromium.launch({ chromiumSandbox: true });
const errors = [];
async function person(name, viewport, video) {
  const ctx = await browser.newContext({ viewport, ...(video ? { recordVideo: { dir: OUT, size: viewport } } : {}) });
  // "GitHub": approves at once, for the installation in `gh.id`, as its Setup URL does.
  const gh = { id: installation, visits: 0 };
  // Playwright cannot intercept a redirect's target, so this takes the server's own answer to
  // `start` (its cookie and state) and sends the browser on as GitHub would.
  await ctx.route("**/api/v1/github/connect/start", async (r) => {
    const res = await r.fetch({ maxRedirects: 0 });
    const to = new URL(res.headers().location, SITE);
    if (to.host !== "github.example") return r.fulfill({ response: res });
    gh.visits++;
    const back = `${SITE}/api/v1/github/connect/callback?installation_id=${gh.id}&setup_action=install&state=${to.searchParams.get("state")}`;
    return r.fulfill({ response: res, headers: { ...res.headers(), location: back } });
  });
  const page = await ctx.newPage();
  page.setDefaultTimeout(25_000);
  page.on("pageerror", (e) => errors.push(String(e)));
  // The browser logs a refused request itself (the name in use answers 409, on purpose).
  page.on("console", (m) => m.type() === "error" && !m.text().startsWith("Failed to load resource") && errors.push(`${new URL(page.url()).pathname}: ${m.text()}`));
  await page.goto(`${SITE}/sign-in`, { waitUntil: "load" });
  await page.waitForSelector('#main[data-behaviors="ready"]');
  await page.fill("#signin-form input[name=username]", name);
  await page.fill("#signin-form input[type=password]", password);
  await page.click("#signin-form button[type=submit]");
  await page.waitForURL(/dashboard/);
  return { ctx, page, gh };
}
// caret "initial": otherwise Playwright hides the caret with a style React reports as a mismatch.
const wide = async (page, what) => {
  const over = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  check(over <= 0, `${what}: nothing scrolls sideways`);
};
const row = (page, name) => page.locator(`[data-github-repo="acme/${name}"]`);

try {
  const a = await person("anna", { width: 1280, height: 800 }, true);
  const { page } = a;
  // A click before the top bar has hydrated makes React redo it (#149), so wait for the page.
  await page.goto(`${SITE}/settings/integrations`, { waitUntil: "networkidle" });
  await page.getByRole("link", { name: "Connect GitHub" }).first().click();
  await page.waitForURL(/integrations\/github/);
  await page.getByRole("heading", { name: "Choose repositories on GitHub" }).waitFor();
  await page.screenshot({ path: join(OUT, "1-connect.png"), caret: "initial" });

  a.gh.id = 501;
  await page.getByRole("link", { name: "Connect GitHub", exact: true }).click();
  await page.waitForURL(/error=github_no_access/);
  check(await page.getByText("doesn\u2019t administer a repository in that installation").isVisible(), "a forged installation id is refused in plain words");
  a.gh.id = installation;
  await page.getByRole("link", { name: "Connect GitHub", exact: true }).click();
  await page.waitForURL(/installation=/);
  await row(page, "storefront").waitFor();
  check((await row(page, "billing-api").count()) === 0, "a repository anna cannot administer is left out");
  await page.screenshot({ path: join(OUT, "2-choose.png"), caret: "initial" });

  await row(page, "storefront").getByRole("button").click();
  await row(page, "storefront").getByRole("link", { name: "Open storefront" }).waitFor();
  check(true, "one press runs a repository on Lorx");
  await row(page, "taken-name").getByRole("button").click();
  await row(page, "taken-name").getByRole("button", { name: "Use my taken-name" }).click();
  await row(page, "taken-name").getByRole("link", { name: "Open taken-name" }).waitFor();
  check(true, "a name already in use offers the existing repository");
  await page.screenshot({ path: join(OUT, "3-running.png"), caret: "initial" });
  await page.goto(`${SITE}/anna/storefront/settings/github`);
  check(await page.getByRole("link", { name: "acme/storefront" }).first().isVisible(), "the repository's own settings show the link");

  await github("suspend");
  await page.reload();
  await page.getByText("can\u2019t reach acme/storefront").or(page.getByText("can't reach acme/storefront")).waitFor();
  await page.screenshot({ path: join(OUT, "4-suspended.png"), caret: "initial" });
  await page.goto(`${SITE}/settings/integrations/github`);
  check(await page.getByText("Lorx is suspended on acme").isVisible(), "a suspended app says so and what to do");
  await github("restore");
  await page.reload();
  await row(page, "storefront").getByRole("link", { name: "Open storefront" }).waitFor();
  check(true, "and it comes back by itself");
  await a.ctx.close();

  const phone = await person("anna", { width: 390, height: 844 }, true);
  for (const [path, name] of [["/settings/integrations/github", "phone-choose"], ["/settings/integrations", "phone-integrations"], ["/actions", "phone-runs"]]) {
    await phone.page.goto(`${SITE}${path}`);
    await phone.page.locator("h1").waitFor();
    await wide(phone.page, `${path} on a phone`);
    await phone.page.screenshot({ path: join(OUT, `${name}.png`), caret: "initial" });
  }
  await phone.ctx.close();

  const bob = await person("bob", { width: 390, height: 844 });
  await bob.page.goto(`${SITE}/settings/integrations/github`);
  check(await bob.page.getByText("First, link your GitHub account").isVisible(), "without GitHub linked, that comes first");
  await wide(bob.page, "linking first on a phone");
  await bob.page.screenshot({ path: join(OUT, "phone-link-first.png"), caret: "initial" });
  check(bob.gh.visits === 0, "and GitHub is not opened");
  await bob.ctx.close();
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join(" | ")}` : ""}`);
} catch (e) {
  check(false, String(e).split("\n").slice(0, 3).join(" "));
} finally {
  await browser.close();
  server.stdin.end();
  stop();
}
process.exit(failures ? 1 : 0);
