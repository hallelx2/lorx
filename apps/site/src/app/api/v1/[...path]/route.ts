// /api/v1/* on the web app's origin is lorx-server's API, proxied at request time. The API is
// then same-origin for the browser: session cookies stay first-party (and can be __Host-
// cookies), and GitHub's callback lands on this site. Where the API lives (LORX_API_ORIGIN) is
// read at runtime, so one build serves any deployment.
//
// Bodies stream both ways, redirects pass through untouched (the GitHub callback is one), every
// Set-Cookie is kept, and the client's address is forwarded for the API's rate limits and audit
// log (run lorx-server with auth.proxy_hops counting this hop).

import type { NextRequest } from "next/server";

export const dynamic = "force-dynamic";

/** Hop-by-hop headers (RFC 9110 §7.6.1), plus the ones fetch sets itself. */
const DROP = new Set(["connection", "keep-alive", "proxy-connection", "transfer-encoding", "upgrade", "te", "trailer", "host", "content-length"]);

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
    if (!DROP.has(key.toLowerCase())) headers.set(key, value);
  });
  // x-forwarded-for passes through as Next received it: Next appends the connecting client, so
  // lorx-server (with auth.proxy_hops counting this hop and any in front of it) reads the real
  // address from the right.
  const hasBody = !["GET", "HEAD"].includes(request.method);
  const res = await fetch(target, {
    method: request.method,
    headers,
    body: hasBody ? request.body : undefined,
    redirect: "manual",
    // Stream the request body instead of buffering it.
    ...(hasBody ? { duplex: "half" } : {}),
  } as RequestInit);
  const out = new Headers();
  res.headers.forEach((value, key) => {
    if (!DROP.has(key.toLowerCase()) && key.toLowerCase() !== "set-cookie" && key.toLowerCase() !== "content-encoding") out.set(key, value);
  });
  for (const cookie of res.headers.getSetCookie()) out.append("set-cookie", cookie);
  return new Response(res.body, { status: res.status, statusText: res.statusText, headers: out });
}

export { forward as GET, forward as POST, forward as PUT, forward as PATCH, forward as DELETE, forward as HEAD };
