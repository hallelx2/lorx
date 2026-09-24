// lorx-relay: a fixed public address for a Lorx server that has none of its own (HAL-1527).
//
// While lorx serve runs on a laptop, it is reachable only through a Cloudflare quick tunnel
// whose address changes every time the tunnel starts. The laptop's start script writes the
// current address to KV (key "origin"); this Worker, at a fixed workers.dev address, forwards
// every request there: the web app's API calls and git over HTTPS alike. Bodies stream both
// ways, redirects and cookies pass through untouched.
//
// The client's address. lorx-server rate-limits per address and shows where a device asked
// from, so what it receives must not be chosen by the client. The relay drops every
// forwarding header it is sent and sends one address: the X-Forwarded-For the Lorx web app
// set, when the request proves it comes from the web app (the shared RELAY_KEY), and
// otherwise the address Cloudflare saw connect (CF-Connecting-IP).

const HOP_BY_HOP = new Set([
  "connection", "keep-alive", "proxy-connection", "transfer-encoding", "upgrade", "te", "trailer", "host",
]);
const ORIGIN_TTL_MS = 10_000;
let cached = { origin: null, at: 0 };

async function currentOrigin(env) {
  if (cached.origin && Date.now() - cached.at < ORIGIN_TTL_MS) return cached.origin;
  const origin = await env.RELAY.get("origin");
  cached = { origin, at: Date.now() };
  return origin;
}

function unreachable() {
  return Response.json(
    { error: { code: "api_unreachable", message: "Lorx is not answering right now. Try again in a moment.", request_id: "" } },
    { status: 502, headers: { "retry-after": "30" } },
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

function clientAddress(request, env) {
  const fromWeb = sameKey(request.headers.get("x-lorx-relay-key") ?? "", env.RELAY_KEY ?? "");
  const forwarded = request.headers.get("x-forwarded-for")?.split(",").map((s) => s.trim()).filter(Boolean).pop();
  if (fromWeb && forwarded && IP.test(forwarded)) return forwarded;
  return request.headers.get("cf-connecting-ip") ?? "";
}

export default {
  async fetch(request, env) {
    const origin = await currentOrigin(env);
    if (!origin) return unreachable();
    const url = new URL(request.url);
    const target = new URL(url.pathname + url.search, origin);

    const headers = new Headers();
    for (const [k, v] of request.headers) {
      const key = k.toLowerCase();
      if (HOP_BY_HOP.has(key) || key.startsWith("cf-") || key.startsWith("x-forwarded-") || key === "forwarded"
        || key === "x-real-ip" || key === "x-lorx-relay-key") continue;
      headers.set(k, v);
    }
    const client = clientAddress(request, env);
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
    // 52x (and 530, "tunnel not found") come from Cloudflare, not from Lorx: the laptop or its
    // tunnel is down. Answer in the API's own shape rather than with Cloudflare's HTML page.
    if (res.status >= 520 && res.status <= 530) return unreachable();
    return res;
  },
};
