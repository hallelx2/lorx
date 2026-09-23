// A stand-in for lorx-server while the design and interaction checks run (verify, test:app,
// test:interactions). App pages confirm the session with the API before rendering, and the
// wired pages (register, device) call it, so this answers as the design's signed-in user with
// the same statuses, error codes and messages the real server sends. It is test tooling only:
// `bun run test:e2e` is the check that runs against the real server.
//
// Fixed values, mirroring the design's own examples:
//   sign in:     hallelx2@lorx.dev (or hallelx2) / STUB_PASSWORD
//   device code: WDJB-MJHT is waiting; AAAA-AAAA has expired; anything else is unknown
import { createServer } from "node:http";

export const STUB_PASSWORD = "correct horse battery";
export const STUB_DEVICE_CODE = "WDJB-MJHT";
export const STUB_EXPIRED_CODE = "AAAA-AAAA";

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
 * Starts the stand-in on `port`. Returns { origin, close, calls, reset }: `calls` lists
 * "METHOD /path" for every request, so a check can assert what the page sent.
 */
export function startStubApi(port) {
  const calls = [];
  const stepUps = new Set();
  let settled = new Set(); // device codes already approved or denied

  const server = createServer(async (req, res) => {
    const url = new URL(req.url ?? "/", "http://stub");
    const path = url.pathname.replace(/^\/api\/v1/, "");
    const route = `${req.method} ${path}`;
    calls.push(route);
    res.setHeader("content-type", "application/json");

    if (route === "GET /me") return res.end(JSON.stringify(ME));
    if (route === "GET /auth/csrf") return res.end(JSON.stringify({ token: "verify" }));
    if (route === "GET /auth/providers") return res.end(JSON.stringify({ github: false }));

    if (route === "POST /auth/signin") {
      const { username_or_email: who = "", password } = await body(req);
      if (![ME.email, ME.username].includes(who.toLowerCase()) || password !== STUB_PASSWORD) {
        return error(res, 401, "invalid_credentials", "That username or password isn't right.");
      }
      res.setHeader("set-cookie", "lorx_session=design-check; Path=/; HttpOnly; SameSite=Lax");
      return res.end(JSON.stringify({ user: ME }));
    }
    if (route === "POST /auth/signout") {
      res.statusCode = 204;
      res.setHeader("set-cookie", "lorx_session=; Path=/; Max-Age=0");
      return res.end();
    }
    if (route === "POST /auth/step-up") {
      const { password } = await body(req);
      if (password !== STUB_PASSWORD) return error(res, 401, "invalid_credentials", "That password isn't right.");
      const id = `su_stub_${stepUps.size + 1}`;
      stepUps.add(id);
      return res.end(JSON.stringify({ step_up_id: id, expires_at: new Date(Date.now() + 300_000).toISOString() }));
    }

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
    /** Forget approvals, denials and step-ups, so each check starts from the same state. */
    reset: () => {
      calls.length = 0;
      stepUps.clear();
      settled = new Set();
    },
    close: () => server.close(),
  };
}

/** The session cookie the checks' browser carries, so the sign-in gate lets it through. */
export const SESSION_COOKIE = { name: "lorx_session", value: "design-check" };
