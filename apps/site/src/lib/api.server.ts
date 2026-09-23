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

/** A client for this request, carrying the visitor's cookie. */
export async function createServerLorxClient() {
  const cookie = (await headers()).get("cookie");
  return createClient<paths>({
    baseUrl: serverOrigin(),
    headers: cookie ? { cookie } : undefined,
  });
}
