// A stand-in for lorx-server while the design and interaction checks run (verify, test:app,
// test:interactions). App pages confirm the session with the API before rendering, and the
// wired pages (register, device) call it, so this answers as the design's signed-in user with
// the same statuses, error codes and messages the real server sends. It is test tooling only:
// `bun run test:e2e` is the check that runs against the real server.
//
// Fixed values, mirroring the design's own examples:
//   sign in:     hallelx2@lorx.dev (or hallelx2) / STUB_PASSWORD
//   device code: WDJB-MJHT is waiting; AAAA-AAAA has expired; anything else is unknown
//   session:     any lorx_session cookie is live, except REVOKED_SESSION
//   CSRF:        unsafe calls need x-csrf-token matching GET /auth/csrf, as the server
//   account:     tokens, SSH keys, identities and the security log (Settings → Account) start
//                from the design's examples; risky calls need a step-up, as on the server
// A check can switch modes with `set({ passwordless, signoutFails, csrf, providers, identities })`.
import { createServer } from "node:http";

export const STUB_PASSWORD = "correct horse battery";
export const STUB_DEVICE_CODE = "WDJB-MJHT";
export const STUB_EXPIRED_CODE = "AAAA-AAAA";
export const REVOKED_SESSION = "revoked";

const ME = {
  id: "01J0000000000000000000DEMO",
  username: "hallelx2",
  name: "Halleluyah Oludele",
  email: "hallelx2@lorx.dev",
  emails: [{ address: "hallelx2@lorx.dev", primary: true, verified: true }],
  has_password: true,
  second_factors: [],
  identities: [],
  created_at: "2026-01-01T00:00:00Z",
  limited: false,
};

const deviceRequest = () => ({
  user_code: STUB_DEVICE_CODE,
  client: { id: "bit", name: "bit", version: "0.3.1", host: "hallelx2-mbp", os: "macOS 15", arch: "arm64" },
  requested_capabilities: ["code:write", "change_requests:write", "review", "runs:write", "ssh_signing_key"],
  cannot: ["settings", "secrets", "access"],
  asked_at: new Date(Date.now() - 12_000).toISOString(),
  expires_at: new Date(Date.now() + 15 * 60_000).toISOString(),
  ip: "102.89.0.1",
  same_address_as_you: true,
  ssh_key_fingerprint: "SHA256:Qx3bT0wYl3mM1b6pD2bH0zC9n1rXv0y8s4VQ1f2kL7o",
});

const DAY = 86_400_000;
const at = (ms) => new Date(Date.now() + ms).toISOString();
const perms = (p) => ({ code: "none", change_requests: "none", issues: "none", runs: "none", releases: "none", create_repos: false, ...p });

/** The design's three tokens, as the server would list them. */
const designTokens = () => [
  { id: "01JTOKEN00000000000000REL1", kind: "pat", name: "release script", display: "lorx_pat_…a1f3", repo_scope: { kind: "repo", repo: "hallelx2/lorx" }, permissions: perms({ code: "read", releases: "write", runs: "write" }), status: "active", created_at: at(-9 * DAY), expires_at: at(21 * DAY), max_expires_at: at(356 * DAY), last_used_at: at(-DAY), last_used_ip: "102.89.0.1", revoked_at: null },
  { id: "01JTOKEN00000000000000GRF2", kind: "pat", name: "grafana panel", display: "lorx_pat_…77c0", repo_scope: { kind: "all_mine", repo: null }, permissions: perms({ runs: "read" }), status: "active", created_at: at(-30 * DAY), expires_at: at(330 * DAY), max_expires_at: at(335 * DAY), last_used_at: at(-4 * 60_000), last_used_ip: "102.89.0.1", revoked_at: null },
  { id: "01JTOKEN00000000000000OLD3", kind: "pat", name: "old deploy hook", display: "lorx_pat_…9d2e", repo_scope: { kind: "repo", repo: "hallelx2/docs" }, permissions: perms({ code: "write" }), status: "expired", created_at: at(-60 * DAY), expires_at: at(-3 * DAY), max_expires_at: at(305 * DAY), last_used_at: at(-14 * DAY), last_used_ip: "102.89.0.1", revoked_at: null },
];

/** The design's three keys. */
const designKeys = () => [
  { id: "01JKEY0000000000000000MBP1", name: "MacBook Pro", usage: "both", algorithm: "ssh-ed25519", fingerprint: "SHA256:q3v9Hf2LwZ0mQpYx1b7N4cDe8kRtUo5sVaGhJiLrT8k", public_key: "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMbpKey1", created_at: at(-120 * DAY), last_used_at: at(-2 * 3600_000) },
  { id: "01JKEY0000000000000000BLD2", name: "Build server", usage: "auth", algorithm: "ssh-ed25519", fingerprint: "SHA256:Z81nWmPqAbCdEfGhIjKlMnOpQrStUvWxYz0123450cX4", public_key: "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIBuildKey2", created_at: at(-90 * DAY), last_used_at: at(-3 * DAY) },
  { id: "01JKEY0000000000000000OLD3", name: "Old desktop", usage: "both", algorithm: "ssh-rsa", fingerprint: "SHA256:c7Jd2AueXyZaBcDeFgHiJkLmNoPqRsTuVwXyZ01234Kp9s", public_key: "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABOldKey3", created_at: at(-400 * DAY), last_used_at: at(-120 * DAY) },
];

const designEvents = () => [
  { id: "01JEVT00000000000000000003", occurred_at: at(-2 * 60_000), action: "auth.signin", actor: "user", ip: "102.89.0.1", user_agent: "Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0", request_id: "req_stub_3", details: { remember: true } },
  { id: "01JEVT00000000000000000002", occurred_at: at(-DAY), action: "token.create", actor: "user", ip: "102.89.0.1", user_agent: "Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0", request_id: "req_stub_2", details: { name: "release script" } },
  { id: "01JEVT00000000000000000001", occurred_at: at(-2 * DAY), action: "auth.signin_failed", actor: "anonymous", ip: "41.58.0.9", user_agent: "curl/8.9.1", request_id: "req_stub_1", details: {} },
];

const error = (res, status, code, message) => {
  res.statusCode = status;
  res.end(JSON.stringify({ error: { code, message, request_id: "req_stub" } }));
};

async function body(req) {
  let text = "";
  for await (const chunk of req) text += chunk;
  try {
    return JSON.parse(text || "{}");
  } catch {
    return {};
  }
}

/**
 * Starts the stand-in on `port`. Returns { origin, close, calls, bodies, set, reset }: `calls`
 * lists "METHOD /path" for every request and `bodies` the last body per route, so a check can
 * assert what the page sent.
 */
// The GitHub App on two accounts, and one repository in each state the connect page shows.
const INSTALLATIONS = [
  { installation_id: 7, account: "hallelx2", account_type: "User", suspended: false },
  { installation_id: 8, account: "an-organisation-with-a-long-name", account_type: "Organization", suspended: false },
];
const githubRepo = (name, over = {}) => ({ owner: "hallelx2", name, full_name: `hallelx2/${name}`, private: true, archived: false, lorx_repo: null, taken: false, deleted_repo: null, paused: false, access_lost: false, ...over });
const GITHUB_REPOS = [
  githubRepo("storefront"),
  githubRepo("a-repository-whose-name-is-much-longer-than-a-phone-is-wide-1234567890"),
  githubRepo("billing", { lorx_repo: "hallelx2/billing" }),
  githubRepo("docs", { lorx_repo: "hallelx2/docs", access_lost: true }),
  githubRepo("shared", { private: false, taken: true }),
];

export function startStubApi(port) {
  const calls = [];
  const bodies = {};
  const stepUps = new Set();
  let settled = new Set(); // device codes already approved or denied
  let mode = {};
  let csrfToken = "verify";
  let repos = [];
  let tokens = designTokens();
  let keys = designKeys();
  let runners = designRunners();
  let events = designEvents();
  let seq = 0;
  const stepUpRequired = (res) =>
    error(res, 403, "step_up_required", "Confirm it's you: re-enter your password (POST /api/v1/auth/step-up), then retry with the x-lorx-step-up header.");
  const log = (action, details) => events.unshift({ id: `01JEVTSTUB${String(++seq).padStart(16, "0")}`, occurred_at: new Date().toISOString(), action, actor: "user", ip: "127.0.0.1", user_agent: "stub", request_id: `req_stub_e${seq}`, details });

  const server = createServer(async (req, res) => {
    const url = new URL(req.url ?? "/", "http://stub");
    const path = url.pathname.replace(/^\/api\/v1/, "");
    const route = `${req.method} ${path}`;
    calls.push(route);
    res.setHeader("content-type", "application/json");
    const unsafe = !["GET", "HEAD", "OPTIONS"].includes(req.method ?? "GET");
    const payload = unsafe ? await body(req) : {};
    bodies[route] = payload;
    const session = /(?:^|;\s*)lorx_session=([^;]*)/.exec(req.headers.cookie ?? "")?.[1];

    if (unsafe && req.headers["x-csrf-token"] !== csrfToken) {
      return error(res, 403, "csrf_failed", "The request was missing its CSRF token. Reload the page and try again.");
    }
    if (route === "GET /me") {
      if (!session || session === REVOKED_SESSION) return error(res, 401, "unauthenticated", "Sign in first.");
      return res.end(JSON.stringify({ ...ME, has_password: !mode.passwordless, identities: (mode.identities ?? []).map((i) => i.provider) }));
    }
    if (route === "GET /auth/csrf") return res.end(JSON.stringify({ token: csrfToken }));
    if (route === "GET /auth/providers") return res.end(JSON.stringify({ github: false, google: false, github_app: true, ...mode.providers }));

    if (route === "GET /github/installations") return res.end(JSON.stringify({ github_login: ME.username, items: INSTALLATIONS }));
    if (/^GET \/github\/installations\/\d+\/repos$/.test(route)) return res.end(JSON.stringify(url.searchParams.get("page") === "2" ? { items: [githubRepo("last")], next_page: null } : { items: GITHUB_REPOS, next_page: 2 }));

    if (route === "POST /auth/signin") {
      const { username_or_email: who = "", password } = payload;
      if (![ME.email, ME.username].includes(who.toLowerCase()) || password !== STUB_PASSWORD) {
        return error(res, 401, "invalid_credentials", "That username or password isn't right.");
      }
      res.setHeader("set-cookie", "lorx_session=design-check; Path=/; HttpOnly; SameSite=Lax");
      return res.end(JSON.stringify({ user: ME }));
    }
    if (route === "POST /auth/signout") {
      if (mode.signoutFails) return error(res, 500, "internal", "Something went wrong on our side.");
      res.statusCode = 204;
      res.setHeader("set-cookie", "lorx_session=; Path=/; Max-Age=0");
      return res.end();
    }
    if (route === "POST /auth/step-up") {
      if (mode.passwordless) return error(res, 409, "no_password", "Your account has no password to confirm with.");
      if (payload.password !== STUB_PASSWORD) return error(res, 401, "invalid_credentials", "That password isn't right.");
      const id = `su_stub_${stepUps.size + 1}`;
      stepUps.add(id);
      return res.end(JSON.stringify({ step_up_id: id, expires_at: new Date(Date.now() + 300_000).toISOString() }));
    }
    // Reset links: "stub-good" works, anything else has expired or been used.
    if (route === "POST /auth/password/reset") {
      if (payload.token !== "stub-good") {
        return error(res, 400, "invalid_token", "That reset link has expired or was already used.");
      }
      if (typeof payload.password !== "string" || payload.password.length < 8) {
        res.statusCode = 422;
        return res.end(JSON.stringify({ error: { code: "validation_failed", message: "Check the highlighted fields.", request_id: "req_stub", fields: { password: "Use at least 8 characters." } } }));
      }
      res.statusCode = 204;
      return res.end();
    }
    // GitHub's step-up round trip, without GitHub: straight back with a confirmation.
    if (route === "GET /auth/github/start" && url.searchParams.get("intent") === "step_up") {
      const id = `su_stub_github_${stepUps.size + 1}`;
      stepUps.add(id);
      const back = url.searchParams.get("return_to") ?? "/dashboard";
      res.statusCode = 302;
      res.setHeader("location", `${back}${back.includes("?") ? "&" : "?"}step_up=${id}`);
      return res.end();
    }

    // Repositories: the account starts with none (the dashboard's empty state); POST /repos
    // applies the real server's name rule, visibility check and conflict answer.
    const userRepos = path.match(/^\/users\/([^/]+)\/repos$/);
    if (req.method === "GET" && userRepos) {
      if (decodeURIComponent(userRepos[1]).toLowerCase() !== ME.username) return error(res, 404, "not_found", "No such user.");
      const mine = session && session !== REVOKED_SESSION;
      return res.end(JSON.stringify({ items: repos.filter((r) => mine || r.visibility === "public"), next_cursor: null }));
    }
    if (route === "POST /repos") {
      if (!session || session === REVOKED_SESSION) return error(res, 401, "unauthenticated", "Sign in first.");
      const name = String(payload.name ?? "").trim();
      const fields = {};
      if (!/^[A-Za-z0-9._-]{1,100}$/.test(name) || name === "." || name === ".." || name.toLowerCase().endsWith(".git")) {
        fields.name = "Use 1 to 100 letters, digits, '.', '-' or '_' (not '.', '..', or ending in '.git').";
      }
      if (!["public", "private"].includes(payload.visibility)) fields.visibility = "Choose public or private.";
      if (String(payload.description ?? "").length > 350) fields.description = "Keep it under 350 characters.";
      if (Object.keys(fields).length) {
        res.statusCode = 422;
        return res.end(JSON.stringify({ error: { code: "validation_failed", message: "Check the highlighted fields.", request_id: "req_stub", fields } }));
      }
      if (repos.some((r) => r.name.toLowerCase() === name.toLowerCase())) return error(res, 409, "conflict", "You already have a repository with that name.");
      const now = new Date().toISOString();
      const repo = {
        id: `stub_repo_${repos.length + 1}`,
        owner: { id: "stub_user", username: ME.username },
        name,
        full_name: `${ME.username}/${name}`,
        description: String(payload.description ?? "").trim(),
        visibility: payload.visibility,
        default_branch: payload.default_branch || "main",
        empty: !payload.init_readme,
        clone_urls: { https: `http://127.0.0.1:${port}/${ME.username}/${name}.git`, ssh: null },
        created_at: now,
        updated_at: now,
        deleted_at: null,
        restorable_until: null,
        viewer: { can: ["read", "push", "admin"] },
      };
      repos.unshift(repo);
      res.statusCode = 201;
      return res.end(JSON.stringify(repo));
    }
    if (req.method === "GET" && /^\/repos\/[^/]+\/[^/]+\/refs\/history$/.test(path)) return res.end(JSON.stringify({ items: [], next_cursor: null }));

    // ── account: tokens, keys, identities, security log ──
    const stepped = stepUps.has(req.headers["x-lorx-step-up"]);
    const send = (status, value) => {
      res.statusCode = status;
      return res.end(value === undefined ? undefined : JSON.stringify(value));
    };
    const invalid = (fields) => {
      res.statusCode = 422;
      return res.end(JSON.stringify({ error: { code: "validation_failed", message: "Check the highlighted fields.", request_id: "req_stub", fields } }));
    };
    if (route === "GET /user/tokens") return send(200, { items: tokens });
    if (route === "POST /user/tokens") {
      if (!stepped) return stepUpRequired(res);
      const fields = {};
      const name = String(payload.name ?? "").trim();
      if (!name || name.length > 100) fields.name = "Name it (up to 100 characters).";
      if (![7, 30, 90, 365].includes(payload.expires_in_days)) fields.expires_in_days = "Choose 7, 30, 90 or 365 days.";
      const p = perms(payload.permissions ?? {});
      p.create_repos = p.create_repos === true;
      if (!p.create_repos && Object.entries(p).every(([k, v]) => k === "create_repos" || v === "none")) fields.permissions = "Grant at least one permission.";
      const scope = payload.repo_scope === "all_mine" ? { kind: "all_mine", repo: null } : repos.some((r) => r.full_name === payload.repo_scope?.repo) ? { kind: "repo", repo: payload.repo_scope.repo } : null;
      if (!scope) fields.repo_scope = "No such repository.";
      if (p.create_repos && scope?.kind === "repo") fields.create_repos = "Creating repositories needs a token for all your repositories.";
      if (Object.keys(fields).length) return invalid(fields);
      const secret = `lorx_pat_stub${String(++seq).padStart(4, "0")}${"0".repeat(24)}`;
      const token = { id: `01JTOKENSTUB${String(seq).padStart(14, "0")}`, kind: "pat", name, display: `lorx_pat_…${secret.slice(-4)}`, repo_scope: scope, permissions: p, status: "active", created_at: at(0), expires_at: at(payload.expires_in_days * DAY), max_expires_at: at(365 * DAY), last_used_at: null, last_used_ip: null, revoked_at: null };
      tokens.unshift(token);
      log("token.create", { name });
      return send(201, { token, secret });
    }
    const tok = path.match(/^\/user\/tokens\/([^/]+)(\/renew)?$/);
    if (tok) {
      const t = tokens.find((x) => x.id === tok[1]);
      if (!t) return error(res, 404, "not_found", "Token not found.");
      if (req.method === "POST" && tok[2]) {
        if (!stepped) return stepUpRequired(res);
        if (t.status !== "active") return error(res, 409, "token_inactive", "Only an active token can be renewed. Create a new one.");
        t.expires_at = new Date(Math.min(new Date(t.expires_at).getTime() + 30 * DAY, new Date(t.max_expires_at).getTime())).toISOString();
        log("token.renew", {});
        return send(200, t);
      }
      if (req.method === "DELETE" && !tok[2]) {
        if (t.status === "active") Object.assign(t, { status: "revoked", revoked_at: at(0) });
        else tokens = tokens.filter((x) => x.id !== t.id);
        log(t.status === "revoked" ? "token.revoke" : "token.delete", { name: t.name });
        return send(204);
      }
    }
    // ── runners (HAL-1612) ──
    if (route === "GET /user/runners") return send(200, { items: runners });
    if (route === "POST /user/runners/registration-token") {
      if (!stepped) return stepUpRequired(res);
      return send(201, {
        token: "lorx_rr_stubtoken",
        expires_at: new Date(Date.now() + 3_600_000).toISOString(),
        command: `bit runner register http://127.0.0.1:${port} --token lorx_rr_stubtoken`,
      });
    }
    const rn = /^\/user\/runners\/([^/]+)(\/drain)?$/.exec(path);
    if (rn) {
      const r = runners.find((x) => x.id === rn[1]);
      if (!r) return error(res, 404, "not_found", "Runner not found.");
      if (req.method === "POST" && rn[2]) {
        r.draining = payload.draining;
        r.state = r.state === "offline" ? "offline" : payload.draining ? "draining" : r.job_id ? "busy" : "idle";
        return send(200, r);
      }
      if (req.method === "DELETE" && !rn[2]) {
        runners = runners.filter((x) => x.id !== r.id);
        return send(204);
      }
    }
    if (route === "GET /user/keys") return send(200, { items: keys });
    if (route === "POST /user/keys") {
      if (!stepped) return stepUpRequired(res);
      const key = String(payload.key ?? "").trim();
      if (/PRIVATE KEY/.test(key)) {
        res.statusCode = 422;
        return res.end(JSON.stringify({ error: { code: "private_key", message: "That is a private key. Nothing was stored.", request_id: "req_stub", fields: { key: "That is a private key. Nothing was stored." } } }));
      }
      const m = /^(ssh-ed25519|ecdsa-sha2-\S+|ssh-rsa) ([A-Za-z0-9+/=]{16,})(?: (.*))?$/.exec(key);
      if (!m) return invalid({ key: "That isn't an SSH public key: it should start with ssh-ed25519, ecdsa-sha2- or ssh-rsa." });
      const existing = keys.find((k) => k.public_key === `${m[1]} ${m[2]}`);
      if (existing) return error(res, 409, "key_exists", `You already added this key, as “${existing.name}”. Change what it is for there.`);
      const k = { id: `01JKEYSTUB${String(++seq).padStart(16, "0")}`, name: String(payload.name ?? "").trim() || m[3] || "key", usage: payload.usage, algorithm: m[1], fingerprint: `SHA256:stub${m[2].slice(-20)}`, public_key: `${m[1]} ${m[2]}`, created_at: at(0), last_used_at: null };
      keys.unshift(k);
      log("ssh_key.add", { name: k.name });
      return send(201, k);
    }
    const key = path.match(/^\/user\/keys\/([^/]+)$/);
    if (key) {
      const k = keys.find((x) => x.id === key[1]);
      if (!k) return error(res, 404, "not_found", "Key not found.");
      if (req.method === "PATCH") {
        const pushes = (u) => u === "auth" || u === "both";
        if (payload.usage && pushes(payload.usage) && !pushes(k.usage) && !stepped) return stepUpRequired(res);
        if (payload.name !== undefined) k.name = String(payload.name).trim();
        if (payload.usage) k.usage = payload.usage;
        log("ssh_key.update", { name: k.name });
        return send(200, k);
      }
      if (req.method === "DELETE") {
        keys = keys.filter((x) => x.id !== k.id);
        log("ssh_key.delete", { name: k.name });
        return send(204);
      }
    }
    if (route === "GET /user/identities") return send(200, { items: mode.identities ?? [] });
    const identity = path.match(/^\/user\/identities\/([^/]+)$/);
    if (identity && req.method === "DELETE") {
      if (!stepped) return stepUpRequired(res);
      mode.identities = (mode.identities ?? []).filter((i) => i.id !== identity[1]);
      return send(204);
    }
    if (route === "GET /user/security-events") return send(200, { items: events, next_cursor: null });

    const device = path.match(/^\/device\/([^/]+)(\/approve|\/deny)?$/);
    if (device) {
      const code = decodeURIComponent(device[1]).toUpperCase();
      const action = device[2];
      if (code === STUB_EXPIRED_CODE) return error(res, 410, "code_expired", "That code has expired. Run bit auth login again.");
      if (code !== STUB_DEVICE_CODE || settled.has(code)) {
        return error(res, 404, "not_found", "That code doesn't match a waiting device.");
      }
      if (req.method === "GET" && !action) return res.end(JSON.stringify(deviceRequest()));
      if (req.method === "POST" && action === "/approve") {
        if (!stepUps.has(req.headers["x-lorx-step-up"])) {
          return error(res, 403, "step_up_required", "Confirm it's you: re-enter your password (POST /api/v1/auth/step-up), then retry with the x-lorx-step-up header.");
        }
        settled.add(code);
        res.statusCode = 204;
        return res.end();
      }
      if (req.method === "POST" && action === "/deny") {
        settled.add(code);
        res.statusCode = 204;
        return res.end();
      }
    }

    error(res, 404, "not_found", "stub");
  });
  server.listen(port, "127.0.0.1");
  return {
    origin: `http://127.0.0.1:${port}`,
    calls,
    /** The last JSON body sent to each "METHOD /path". */
    bodies,
    /** Switch modes: { passwordless, signoutFails }, or { csrf: "<new token>" } to rotate it. */
    set: (m) => {
      if (m.csrf) csrfToken = m.csrf;
      mode = { ...mode, ...m };
    },
    /** Forget approvals, denials, step-ups and modes, so each check starts from the same state. */
    reset: () => {
      calls.length = 0;
      for (const k of Object.keys(bodies)) delete bodies[k];
      stepUps.clear();
      settled = new Set();
      repos = [];
      tokens = designTokens();
      keys = designKeys();
      runners = designRunners();
      events = designEvents();
      mode = {};
      csrfToken = "verify";
    },
    /** A runner checking in with the registration token, as `bit runner register` would. */
    addRunner: (r) => runners.push({ ...designRunners()[0], id: `rn_stub_${runners.length + 10}`, state: "idle", job_id: null, ...r }),
    close: () => server.close(),
  };
}

/** Runners in each state the page draws: busy, offline with a routing label, and draining. */
function designRunners() {
  const base = { scope: "account", repo_id: null, os: "linux", arch: "x64", version: "bit 0.1.4", created_at: "2026-09-20T10:00:00Z", draining: false };
  return [
    { ...base, id: "rn_stub_1", name: "laptop", labels: ["fast", "linux", "x64"], state: "busy", job_id: "job_stub_1", last_seen_at: new Date().toISOString() },
    { ...base, id: "rn_stub_2", name: "gpu-box", labels: ["gpu", "linux", "x64"], state: "offline", job_id: null, last_seen_at: "2026-09-27T08:00:00Z" },
    { ...base, id: "rn_stub_3", name: "mac-mini", labels: ["macos", "arm64"], os: "macos", arch: "arm64", state: "draining", draining: true, job_id: null, last_seen_at: new Date().toISOString() },
  ];
}

/** The session cookie the checks' browser carries, so the sign-in gate lets it through. */
export const SESSION_COOKIE = { name: "lorx_session", value: "design-check" };
