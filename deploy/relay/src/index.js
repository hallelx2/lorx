// lorx-relay: a fixed public address for a Lorx server that has none of its own (HAL-1527).
//
// While lorx serve runs on a laptop, it is reachable only through a Cloudflare quick tunnel
// whose address changes every time the tunnel starts. The laptop's start script writes the
// current address to KV (key "origin", as { url, published_at }) and refreshes it every few
// minutes; this Worker, at a fixed workers.dev address, forwards every request there: the web
// app's API calls and git over HTTPS alike. Bodies stream both ways, redirects and cookies
// pass through untouched.
//
// Only ever to that one origin: the request's path is set on the origin's URL, never parsed
// against it (a path like `//example.com/` would otherwise name another host and turn the
// relay into an open proxy). An address the laptop has not refreshed for STALE_AFTER_MS is not
// used: a laptop that crashed or slept leaves a tunnel name that could later belong to
// someone else.
//
// The client's address. lorx-server rate-limits per address and shows where a device asked
// from, so what it receives must not be chosen by the client. The relay drops every
// forwarding header it is sent and sends one address: the X-Forwarded-For the Lorx web app
// set, when the request proves it comes from the web app (the shared RELAY_KEY), and
// otherwise the address Cloudflare saw connect (CF-Connecting-IP).

const HOP_BY_HOP = new Set([
  "connection", "keep-alive", "proxy-connection", "transfer-encoding", "upgrade", "te", "trailer", "host",
]);
// KV reads are cached at the edge for up to KV_CACHE_SECONDS, and here per isolate for
// ORIGIN_TTL_MS: a new address takes up to about 40 s to reach every request.
const KV_CACHE_SECONDS = 30;
const ORIGIN_TTL_MS = 10_000;
const STALE_AFTER_MS = 15 * 60_000;
let cached = { origin: null, at: 0 };

async function currentOrigin(env) {
  if (Date.now() - cached.at < ORIGIN_TTL_MS) return cached.origin;
  let origin = null;
  const stored = await env.RELAY.get("origin", { type: "json", cacheTtl: KV_CACHE_SECONDS }).catch(() => null);
  if (stored && typeof stored.url === "string" && typeof stored.published_at === "number"
    && Date.now() - stored.published_at < STALE_AFTER_MS) {
    try {
      const u = new URL(stored.url);
      if (u.protocol === "https:" && u.hostname.endsWith(".trycloudflare.com") && u.hostname !== "api.trycloudflare.com") {
        origin = u.origin;
      }
    } catch {
      // not a URL: treat as down
    }
  }
  cached = { origin, at: Date.now() };
  return origin;
}

function unreachable() {
  return Response.json(
    { error: { code: "api_unreachable", message: "Lorx is not answering right now. Try again in a moment.", request_id: "" } },
    { status: 502, headers: { "retry-after": "30" } },
  );
}

function misconfigured() {
  return Response.json(
    { error: { code: "relay_misconfigured", message: "The web app sent no client address to the relay.", request_id: "" } },
    { status: 500 },
  );
}

/** Equal-time comparison, so the key cannot be found a byte at a time. */
function sameKey(a, b) {
  if (!a || !b || a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

const IP = /^[0-9a-fA-F.:]{2,45}$/;

/** The client's address, or null when the web app vouched for a request but sent none. */
function clientAddress(request, env) {
  const fromWeb = sameKey(request.headers.get("x-lorx-relay-key") ?? "", env.RELAY_KEY ?? "");
  if (fromWeb) {
    const forwarded = request.headers.get("x-forwarded-for")?.split(",").map((s) => s.trim()).filter(Boolean).pop();
    // Falling back to CF-Connecting-IP here would put every web user behind Vercel's few
    // addresses, silently: refuse instead, so the misconfiguration shows.
    return forwarded && IP.test(forwarded) ? forwarded : null;
  }
  return request.headers.get("cf-connecting-ip") ?? "";
}

export default {
  async fetch(request, env) {
    const origin = await currentOrigin(env);
    if (!origin) return unreachable();
    const url = new URL(request.url);
    const target = new URL(origin);
    target.pathname = url.pathname;
    target.search = url.search;
    if (target.origin !== origin) return unreachable();

    const client = clientAddress(request, env);
    if (client === null) return misconfigured();

    const headers = new Headers();
    for (const [k, v] of request.headers) {
      const key = k.toLowerCase();
      if (HOP_BY_HOP.has(key) || key.startsWith("cf-") || key.startsWith("x-forwarded-") || key === "forwarded"
        || key === "x-real-ip" || key === "x-lorx-relay-key") continue;
      headers.set(k, v);
    }
    if (client) headers.set("x-forwarded-for", client);
    headers.set("x-forwarded-proto", "https");
    headers.set("x-forwarded-host", url.host);

    const hasBody = !["GET", "HEAD"].includes(request.method);
    let res;
    try {
      res = await fetch(target, {
        method: request.method,
        headers,
        body: hasBody ? request.body : undefined,
        redirect: "manual",
      });
    } catch {
      return unreachable();
    }
    // 52x/530 come from Cloudflare (the tunnel is gone); a non-JSON 502-504 comes from
    // cloudflared (lorx serve is not answering behind it). Lorx's own errors are JSON.
    const json = (res.headers.get("content-type") ?? "").includes("json");
    if ((res.status >= 520 && res.status <= 530) || (res.status >= 502 && res.status <= 504 && !json)) {
      return unreachable();
    }
    return res;
  },
};
