// End to end on Settings → Account against a live Lorx (the site and its real API), signed in
// as a designated test account:
//   - personal access tokens: create (step-up with the password, a wrong one first), the secret
//     shown once and gone from the page after, push over HTTPS with it, renew, revoke (and the
//     revoked token no longer works), delete;
//   - SSH keys: a private key is refused before it leaves the browser, a malformed key shows the
//     server's error in place, add a freshly generated key and `git ls-remote` over SSH with it,
//     the same key again is refused, rename it, remove it (and SSH access stops);
//   - the security log shows what happened.
// Screenshots go to verify-out/account-*.png. Secrets are never printed.
//
//   SITE_URL=http://localhost:4054 \
//   LORX_E2E_USERNAME=… LORX_E2E_PASSWORD=… \
//   LORX_E2E_REPO=owner/name LORX_E2E_GIT_HTTPS=https://git.lorx.space LORX_E2E_GIT_SSH=git@git.lorx.space \
//   node scripts/e2e-account.mjs
//
// Step-up: a session younger than the server's auth.step_up_grace_secs counts as confirmed, so
// the check waits until its session is older than STEP_UP_GRACE_SECS (default 300) before the
// first risky action, to see the password dialog for real.
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync, chmodSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";

const ROOT = new URL("..", import.meta.url).pathname;
const OUT = join(ROOT, "verify-out");
mkdirSync(OUT, { recursive: true });
const need = (k) => {
  const v = process.env[k];
  if (!v) {
    console.error(`Set ${k}.`);
    process.exit(2);
  }
  return v;
};
const SITE = (process.env.SITE_URL ?? "http://localhost:4054").replace(/\/+$/, "");
const USER = need("LORX_E2E_USERNAME");
const PASSWORD = need("LORX_E2E_PASSWORD");
const REPO = need("LORX_E2E_REPO");
const GIT_HTTPS = need("LORX_E2E_GIT_HTTPS").replace(/\/+$/, "");
const GIT_SSH = need("LORX_E2E_GIT_SSH");
const GRACE = Number(process.env.STEP_UP_GRACE_SECS ?? 300);
const stamp = Date.now().toString(36);
const dir = mkdtempSync(join(process.env.E2E_TMP ?? tmpdir(), "lorx-e2e-account-"));

let failed = false;
const ok = (m) => console.log(`ok   ${m}`);
const bad = (m) => {
  console.log(`FAIL ${m}`);
  failed = true;
};
const check = (cond, m) => (cond ? ok(m) : bad(m));

// ── git helpers: credentials come from the environment, never from argv or a URL ──
const askpass = join(dir, "askpass.sh");
writeFileSync(askpass, '#!/bin/sh\ncase "$1" in *sername*) printf "%s" "$E2E_GIT_USER";; *) printf "%s" "$E2E_GIT_TOKEN";; esac\n');
chmodSync(askpass, 0o700);
const gitEnv = (extra = {}) => ({ ...process.env, GIT_TERMINAL_PROMPT: "0", GIT_ASKPASS: askpass, GIT_CONFIG_NOSYSTEM: "1", HOME: dir, ...extra });
const git = (args, env, cwd = dir) => spawnSync("git", ["-c", "credential.helper=", ...args], { cwd, env, encoding: "utf8" });

function pushWithToken(token) {
  const env = gitEnv({ E2E_GIT_USER: USER, E2E_GIT_TOKEN: token });
  const work = join(dir, `clone-${Math.random().toString(36).slice(2)}`);
  const clone = git(["clone", "--quiet", `${GIT_HTTPS}/${REPO}.git`, work], env);
  if (clone.status !== 0) return { ok: false, why: `clone: ${clone.stderr.trim().split("\n").pop()}` };
  const branch = `e2e/token-${stamp}`;
  git(["checkout", "-q", "-b", branch], env, work);
  writeFileSync(join(work, `e2e-${stamp}.txt`), `pushed by e2e-account at ${new Date().toISOString()}\n`);
  git(["add", "."], env, work);
  git(["-c", "user.name=lorx e2e", "-c", "user.email=e2e@lorx.invalid", "commit", "-q", "-m", "e2e: token push"], env, work);
  const push = git(["push", "--quiet", "origin", branch], env, work);
  if (push.status !== 0) return { ok: false, why: `push: ${push.stderr.trim().split("\n").pop()}` };
  const del = git(["push", "--quiet", "origin", `:${branch}`], env, work);
  return { ok: true, cleaned: del.status === 0 };
}
const lsRemote = (token) => git(["ls-remote", `${GIT_HTTPS}/${REPO}.git`], gitEnv({ E2E_GIT_USER: USER, E2E_GIT_TOKEN: token })).status === 0;

// ── the browser ──
const browser = await chromium.launch({ chromiumSandbox: true });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 1000 }, permissions: ["clipboard-read", "clipboard-write"] });
const page = await ctx.newPage();
const apiCalls = [];
page.on("request", (r) => r.url().includes("/api/v1/") && apiCalls.push(`${r.method()} ${new URL(r.url()).pathname}`));
page.on("pageerror", (e) => bad(`page error: ${e}`));
page.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && bad(`console error: ${m.text().split("\n")[0].slice(0, 300)}`));
const shot = (name) => page.screenshot({ path: join(OUT, `account-${name}.png`), fullPage: true });
// The toast now showing; with `want`, the one matching it (an earlier toast may still be up).
const toast = async (want) =>
  (await page.locator(".toast.show", want ? { hasText: want } : {}).textContent({ timeout: 8000 }).catch(() => "")) ?? "";
const section = async (id) => {
  await page.locator(`[data-p="${id}"]`).click();
  await page.locator(`section#${id}:not([hidden])`).waitFor();
};

// Sign in through the site's own API route, as the sign-in form does.
const csrf = await (await page.request.get(`${SITE}/api/v1/auth/csrf`)).json();
// Sign-in is rate-limited per address; wait out a 429 as the server asks, a few times.
let signin;
for (let attempt = 0; ; attempt++) {
  signin = await page.request.post(`${SITE}/api/v1/auth/signin`, {
    headers: { "x-csrf-token": csrf.token, "content-type": "application/json" },
    data: { username_or_email: USER, password: PASSWORD, remember: false },
  });
  if (signin.status() !== 429 || attempt >= 5) break;
  const after = Number((await signin.json().catch(() => ({})))?.error?.retry_after ?? 60);
  console.log(`...  sign-in rate-limited; trying again in ${after}s`);
  await new Promise((r) => setTimeout(r, (after + 1) * 1000));
}
if (!signin.ok()) {
  console.error(`FAIL sign in answered ${signin.status()}`);
  process.exit(1);
}
const signedInAt = Date.now();
ok("signed in");

// Leftovers from an earlier run that stopped halfway: tokens and keys named e2e-*.
{
  const h = { "x-csrf-token": csrf.token };
  const tokens = (await (await page.request.get(`${SITE}/api/v1/user/tokens`)).json()).items ?? [];
  const keys = (await (await page.request.get(`${SITE}/api/v1/user/keys`)).json()).items ?? [];
  let n = 0;
  for (const t of tokens.filter((t) => /^e2e-/.test(t.name))) {
    // Revoking a live token keeps it listed; a second delete removes it.
    for (let i = 0; i < 2; i++) await page.request.delete(`${SITE}/api/v1/user/tokens/${t.id}`, { headers: h });
    n++;
  }
  for (const k of keys.filter((k) => /^e2e-/.test(k.name))) {
    await page.request.delete(`${SITE}/api/v1/user/keys/${k.id}`, { headers: h });
    n++;
  }
  if (n) ok(`removed ${n} leftover e2e token(s) and key(s)`);
}

await page.goto(`${SITE}/settings/account`);
await page.locator('#main[data-behaviors="ready"]').waitFor({ timeout: 30000 });
check((await page.locator("main .ph").innerText()).toLowerCase().includes(USER.toLowerCase()), "the header shows the signed-in account");
check(!(await page.locator("main").innerText()).includes("Halleluyah Oludele") || USER === "hallelx2", "no design example names on the page");
await shot("profile");
for (const id of ["tokens", "security", "account"]) {
  await section(id);
  await shot(id);
}
check((await page.locator("section#security [data-security-log] .srow, section#security [data-security-log] li").count()) > 0, "the security log lists events");

// ── wait out the step-up grace period, so the password dialog is exercised for real ──
const wait = GRACE * 1000 + 5000 - (Date.now() - signedInAt);
if (wait > 0) {
  console.log(`...  waiting ${Math.round(wait / 1000)}s for the session to be older than the step-up grace`);
  await page.waitForTimeout(wait);
}

// ── tokens ──
await section("tokens");
await page.reload();
await page.locator('#main[data-behaviors="ready"]').waitFor();
await page.locator("section#tokens:not([hidden])").waitFor();
await shot("tokens-before");
const tokenName = `e2e-${stamp}`;
await page.locator("[data-add-token]").click();
await page.locator("#tk-n").fill(tokenName);
await page.locator("#tk-r").selectOption("all_mine");
check(await page.locator('[data-perm="create_repos"]').isEnabled(), "a token for all your repositories may be allowed to create them");
await page.locator("#tk-r").selectOption(`repo:${REPO}`);
check(await page.locator('[data-perm="create_repos"]').isDisabled(), "a token for one repository may not create them");
await page.locator('[data-perm="code"]').selectOption("write");
for (const k of ["change_requests", "runs", "releases"]) await page.locator(`[data-perm="${k}"]`).selectOption("none");
await page.locator("#tok").getByRole("button", { name: "Create token" }).click();
await page.locator("#su-pw").waitFor({ timeout: 10000 });
ok("creating a token asks for the password (step_up_required)");
await page.locator("#su-pw").fill(`${PASSWORD}-wrong`);
await page.getByRole("button", { name: "Confirm", exact: true }).click();
check(!!(await page.locator("#su-err").textContent({ timeout: 10000 }).catch(() => "")), "a wrong password is refused in place");
await page.locator("#su-pw").fill(PASSWORD);
await page.getByRole("button", { name: "Confirm", exact: true }).click();
await page.locator("[data-secret]").waitFor({ timeout: 15000 });
const secret = (await page.locator("[data-secret]").innerText()).trim();
check(/^lorx_pat_/.test(secret), `the secret is shown once (length ${secret.length})`);
await page.locator("[data-secret]").evaluate((el) => (el.textContent = "lorx_pat_<hidden for the screenshot>"));
await shot("token-created");
await page.locator("[data-tf-done]").click();
const row = page.locator(`[data-token="${tokenName}"]`);
await row.waitFor();
check(!(await page.content()).includes(secret), "after Done the secret is nowhere in the page");
check((await row.locator("code").first().innerText()).includes("…"), "the list shows only the token's display");
await page.reload();
await page.locator('#main[data-behaviors="ready"]').waitFor();
await row.waitFor();
check(!(await page.content()).includes(secret), "not even after reload");

const pushed = pushWithToken(secret);
check(pushed.ok, `the new token pushes to ${REPO} over HTTPS${pushed.ok ? (pushed.cleaned ? " (branch cleaned up)" : " (branch left behind)") : `: ${pushed.why}`}`);

await page.evaluate((n) => (window.__e2eToken = n), tokenName);
// The step-up id lives in the page's memory only, so after the reload above renewing asks again.
// Two risky actions refused together share one password dialog, and both go ahead on its answer
// (the probe account's own probe-git token is renewed alongside, which only extends it).
const second = page.locator('[data-token="probe-git"] [data-renew]');
const both = USER === "lorx-probe" && (await second.count()) === 1 && (await second.isEnabled());
await page.evaluate((both) => {
  document.querySelector(`[data-token="${CSS.escape(window.__e2eToken)}"] [data-renew]`)?.click();
  if (both) document.querySelector('[data-token="probe-git"] [data-renew]')?.click();
}, both).catch(() => {});
const askedAgain = await page.locator("#su-pw").waitFor({ timeout: 5000 }).then(() => true, () => false);
if (askedAgain) {
  check((await page.locator("dialog[open] #su-pw").count()) === 1, "one password dialog, however many actions asked");
  await page.locator("#su-pw").fill(PASSWORD);
  await page.getByRole("button", { name: "Confirm", exact: true }).click();
}
const renewed = await toast(/^Renewed /);
check(/^Renewed /.test(renewed), `renew: "${renewed}"${askedAgain ? " (confirmed again after the reload)" : ""}`);
if (both) {
  await page.waitForTimeout(2500);
  check(!(await page.locator("dialog[open]").count()), "no dialog left open after confirming once");
  check(await row.locator("[data-renew]").isEnabled(), "the first action finished (its button is not stuck)");
  check(await second.isEnabled(), "the second action finished too, on the same confirmation");
}
// Within the same page, the confirmation is reused: renewing again does not ask.
await page.waitForTimeout(3500);
await row.locator("[data-renew]").click();
const askedTwice = await page.locator("#su-pw").waitFor({ timeout: 3000 }).then(() => true, () => false);
check(!askedTwice, "a second risky action within the step-up's lifetime does not ask again");
if (askedTwice) await page.keyboard.press("Escape");
await toast();
await shot("token-renewed");

await row.locator("[data-revoke]").click();
await page.getByRole("button", { name: "Revoke token" }).click();
check(/^Revoked /.test(await toast(/^Revoked /)), "revoke");
await page.waitForTimeout(1500);
check((await row.innerText()).includes("revoked"), "the revoked token is listed as revoked");
check(!lsRemote(secret), "the revoked token no longer reaches the repository");
await shot("token-revoked");
await row.locator("[data-revoke]").click();
await page.getByRole("button", { name: "Delete token" }).click();
check(/^Deleted /.test(await toast(/^Deleted /)), "a revoked token can be deleted");
await page.waitForTimeout(1000);
check((await page.locator(`[data-token="${tokenName}"]`).count()) === 0, "and it leaves the list");
check((await page.locator('[data-token="probe-git"]').count()) === 1 || USER !== "lorx-probe", "the existing probe-git token is untouched");

// ── SSH keys ──
execFileSync("ssh-keygen", ["-q", "-t", "ed25519", "-N", "", "-C", `e2e-${stamp}`, "-f", join(dir, "id_e2e")]);
const pub = readFileSync(join(dir, "id_e2e.pub"), "utf8").trim();
const fingerprint = execFileSync("ssh-keygen", ["-lf", join(dir, "id_e2e.pub")], { encoding: "utf8" }).split(" ")[1];
const sshEnv = gitEnv({
  GIT_SSH_COMMAND: `ssh -i ${join(dir, "id_e2e")} -o IdentitiesOnly=yes -o BatchMode=yes -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile=${join(dir, "known_hosts")}`,
});
const sshLs = () => git(["ls-remote", GIT_SSH.includes("://") ? `${GIT_SSH}/${REPO}.git` : `${GIT_SSH}:${REPO}.git`], sshEnv);
check(sshLs().status !== 0, "before it is added, the key cannot reach the repository");

await section("tokens");
const keyName = `e2e-${stamp}`;
await page.locator("[data-add-key]").click();
await page.locator("#k-n").fill(keyName);
const before = apiCalls.length;
await page.locator("#k-v").fill("-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAA\n-----END OPENSSH PRIVATE KEY-----");
await page.locator("#key").getByRole("button", { name: "Add key" }).click();
check((await page.locator("#k-err").innerText()).includes("private key"), "a pasted private key is refused with a warning");
check(!apiCalls.slice(before).some((c) => c.startsWith("POST /api/v1/user/keys")), "and it never left the browser");
await page.locator("#k-v").fill("ssh-ed25519 not-base64");
await page.locator("#key").getByRole("button", { name: "Add key" }).click();
const malformed = await page.locator("#k-err").textContent({ timeout: 10000 }).catch(() => "");
check(!!malformed && apiCalls.slice(before).some((c) => c.startsWith("POST /api/v1/user/keys")), `the server's refusal of a malformed key shows in place: "${malformed}"`);
await page.locator("#k-v").fill(pub);
await page.locator('#key [data-k-kind] [data-v="auth"]').click();
await page.locator("#key").getByRole("button", { name: "Add key" }).click();
const krow = page.locator(`[data-key="${keyName}"]`);
await krow.waitFor({ timeout: 15000 });
check((await krow.locator(".st2").first().innerText()).trim() === fingerprint, "the key is listed with the fingerprint ssh-keygen prints");
await shot("key-added");
const ls = sshLs();
check(ls.status === 0, `the added key runs git ls-remote over SSH${ls.status === 0 ? "" : `: ${ls.stderr.trim().split("\n").pop()}`}`);

await page.locator("[data-add-key]").click();
await page.locator("#k-v").fill(pub);
await page.locator("#key").getByRole("button", { name: "Add key" }).click();
check(/already added/i.test((await page.locator("#k-err").textContent({ timeout: 10000 }).catch(() => "")) ?? ""), "adding the same key again is refused in place (key_exists)");
await page.keyboard.press("Escape");

await krow.locator("[data-edit-key]").click();
await page.locator("#ke-n").fill(`${keyName}-renamed`);
await page.locator('#key-edit [data-v="both"]').click();
await page.locator("#key-edit").getByRole("button", { name: "Save" }).click();
const renamedRow = page.locator(`[data-key="${keyName}-renamed"]`);
await renamedRow.waitFor({ timeout: 10000 });
check((await renamedRow.innerText()).toLowerCase().includes("push and signing"), "rename and change usage");
await renamedRow.locator("[data-rm-key]").click();
await page.getByRole("button", { name: "Remove key" }).click();
check(/^Removed /.test(await toast(/^Removed /)), "remove the key");
await page.waitForTimeout(1000);
check(sshLs().status !== 0, "a removed key can no longer reach the repository");
check((await page.locator('[data-key="probe"]').count()) === 1 || USER !== "lorx-probe", "the existing probe key is untouched");

// ── the log saw it all ──
await section("security");
await page.reload();
await page.locator('#main[data-behaviors="ready"]').waitFor();
await section("security");
const log = await page.locator("[data-security-log]").innerText();
for (const want of [`Created the token ${tokenName}`, "Confirmed it was you", `Added the SSH key ${keyName}`]) check(log.includes(want), `the security log shows "${want}"`);
await shot("security-after");

await browser.close();
rmSync(dir, { recursive: true, force: true });
console.log(failed ? "\nSOME CHECKS FAILED" : "\nall checks passed");
process.exit(failed ? 1 : 0);
