// /api/v1/* on the web app's origin is lorx-server's API, proxied at request time. The API is
// then same-origin for the browser: session cookies stay first-party (and can be __Host-
// cookies), and GitHub's callback lands on this site. Where the API lives (LORX_API_ORIGIN) is
// read at runtime, so one build serves any deployment.
//
// Bodies stream both ways, redirects pass through untouched (the GitHub callback is one), and
// every Set-Cookie is kept.
//
// The client's address. lorx-server rate-limits sign-in, sign-up and resets per address, and
// /device warns when a request came from a different network, so the address it sees must be
// one the client cannot choose. Next sets X-Forwarded-For only when the request has none, so a
// client talking to Next directly could put anything there. This route therefore never passes
// the header through: it takes the entry the proxies in front of it appended, counting
// LORX_TRUSTED_PROXY_HOPS of them from the right (Cloudflare, Caddy, nginx: 1 each), and sends
// that single address. On Cloudflare Workers, LORX_CLIENT_ADDRESS_HEADER=cf-connecting-ip takes the
// address from the header Cloudflare's edge sets on every request instead (a request that
// brings its own is refused there with error 1000), and the hop count is not used.
//
// The address goes out twice: as X-Forwarded-For and as X-Lorx-Client-Address. A platform may
// rewrite the first on the way out: Cloudflare appends an entry of its own to X-Forwarded-For on
// every request a Worker makes (measured 2026-11-15), which the API's Caddy refuses as not one
// address. Nothing touches the second, and Caddy prefers it (deploy/gcp/Caddyfile). Run lorx-server with auth.proxy_hops counting the hops between this
// site and it: 1 when it calls lorx-server directly, 2 behind the lorx-relay Worker and its
// tunnel (docs/DEPLOY.md). With no trusted
// proxy in front (hops 0, local development) nothing is forwarded and the API sees this server.

import type { NextRequest } from "next/server";
import { clientAddress, platformAddress } from "@/lib/client-address";

export const dynamic = "force-dynamic";

/** Hop-by-hop headers (RFC 9110 §7.6.1), plus the ones fetch sets itself. */
const DROP = new Set(["connection", "keep-alive", "proxy-connection", "transfer-encoding", "upgrade", "te", "trailer", "host", "content-length"]);

/** Proxies in front of this server that append to X-Forwarded-For. */
function trustedHops(): number {
  const n = Number(process.env.LORX_TRUSTED_PROXY_HOPS ?? 0);
  return Number.isInteger(n) && n >= 0 ? n : 0;
}

/** A header the platform in front of this site sets to the client's address, e.g. cf-connecting-ip. */
function addressHeader(): string | undefined {
  const name = (process.env.LORX_CLIENT_ADDRESS_HEADER ?? "").trim().toLowerCase();
  return /^[a-z0-9-]+$/.test(name) ? name : undefined;
}

/** Headers that carry a client address: never passed through, only the one chosen below is sent. */
const ADDRESS_HEADERS = ["x-forwarded-for", "x-real-ip", "forwarded", "cf-connecting-ip", "cf-connecting-ipv6", "true-client-ip", "x-lorx-client-address"];

/** How long to wait for the API to start answering (bodies may then stream for longer). */
const CONNECT_TIMEOUT_MS = 15_000;

function unreachable(): Response {
  return Response.json(
    { error: { code: "api_unreachable", message: "Lorx is not answering right now. Try again in a moment.", request_id: "" } },
    { status: 502 },
  );
}

function apiOrigin(): string {
  const origin = (process.env.LORX_API_ORIGIN ?? "").replace(/\/+$/, "");
  if (!/^https?:\/\//.test(origin)) throw new Error("Set LORX_API_ORIGIN to lorx-server's origin, e.g. http://127.0.0.1:4040");
  return origin;
}

async function forward(request: NextRequest, { params }: { params: Promise<{ path: string[] }> }): Promise<Response> {
  const { path } = await params;
  const target = `${apiOrigin()}/api/v1/${path.map(encodeURIComponent).join("/")}${request.nextUrl.search}`;
  const headers = new Headers();
  request.headers.forEach((value, key) => {
    const k = key.toLowerCase();
    if (!DROP.has(k) && !ADDRESS_HEADERS.includes(k) && k !== "x-lorx-relay-key") headers.set(key, value);
  });
  const platform = addressHeader();
  const client = platform
    ? platformAddress(request.headers.get(platform))
    : clientAddress(request.headers.get("x-forwarded-for"), trustedHops());
  if (client) {
    headers.set("x-forwarded-for", client);
    headers.set("x-lorx-client-address", client);
  }
  // Behind the lorx-relay Worker (deploy/relay), this proves the address above came from this
  // site; the relay ignores forwarded addresses from anyone else.
  const relayKey = process.env.LORX_RELAY_KEY;
  if (relayKey) headers.set("x-lorx-relay-key", relayKey);
  const hasBody = !["GET", "HEAD"].includes(request.method);
  const connect = new AbortController();
  const timer = setTimeout(() => connect.abort(), CONNECT_TIMEOUT_MS);
  let res: Response;
  try {
    res = await fetch(target, {
      method: request.method,
      headers,
      body: hasBody ? request.body : undefined,
      redirect: "manual",
      signal: connect.signal,
      // Stream the request body instead of buffering it.
      ...(hasBody ? { duplex: "half" } : {}),
    } as RequestInit);
  } catch {
    return unreachable();
  } finally {
    clearTimeout(timer);
  }
  const out = new Headers();
  res.headers.forEach((value, key) => {
    if (!DROP.has(key.toLowerCase()) && key.toLowerCase() !== "set-cookie" && key.toLowerCase() !== "content-encoding") out.set(key, value);
  });
  for (const cookie of res.headers.getSetCookie()) out.append("set-cookie", cookie);
  return new Response(res.body, { status: res.status, statusText: res.statusText, headers: out });
}

export { forward as GET, forward as POST, forward as PUT, forward as PATCH, forward as DELETE, forward as HEAD };
