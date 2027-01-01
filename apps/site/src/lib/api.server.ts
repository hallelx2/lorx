// The Lorx API client for server components and route handlers. It calls the API at an
// absolute origin and forwards the visitor's cookie, so the API sees the same session the
// browser has.
import "server-only";
import createClient from "openapi-fetch";
import { headers } from "next/headers";
import type { paths } from "@lorx/api";

/** The API origin as the Next server reaches it, e.g. http://127.0.0.1:4040. Server-only. */
function serverOrigin(): string {
  const origin = process.env.LORX_API_ORIGIN ?? process.env.NEXT_PUBLIC_LORX_API ?? "";
  if (!/^https?:\/\//.test(origin)) {
    throw new Error("Set LORX_API_ORIGIN to the API's absolute origin for server-side calls");
  }
  return origin.replace(/\/+$/, "");
}

/**
 * fetch, trying a read once more when the connection drops before an answer. An answer of any
 * status is final, and a write is never sent twice. Cloudflare allows a page only so many requests
 * (50 on its free plan) and throws for each one past that: trying those again cannot help.
 */
export async function fetchRetryingReads(req: Request): Promise<Response> {
  if (req.method !== "GET") return fetch(req);
  try {
    return await fetch(req.clone());
  } catch (e) {
    const why = e instanceof Error ? `${e.name}: ${e.message}` : String(e);
    const spent = why.includes("Too many subrequests");
    // One line: the Workers log keeps a stack trace but can lose the message above it.
    console.warn(`GET ${new URL(req.url).pathname} dropped, ${spent ? "not retried" : "retrying"}: ${why}`);
    if (spent) throw e;
    return fetch(req);
  }
}

/** A client for this request, carrying the visitor's cookie. */
export async function createServerLorxClient() {
  const cookie = (await headers()).get("cookie");
  return createClient<paths>({
    baseUrl: serverOrigin(),
    fetch: fetchRetryingReads,
    headers: cookie ? { cookie } : undefined,
  });
}
