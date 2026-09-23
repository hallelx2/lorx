// The Lorx API client for the web app. Types come from packages/api (generated from the
// server's OpenAPI document); `import type` keeps them out of the bundle.
import createClient from "openapi-fetch";
import type { components, paths } from "@lorx/api";

export type Schemas = components["schemas"];

/** An error answer from the API, in its one shape: { error: { code, message, request_id } }. */
export class LorxApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    readonly requestId: string,
  ) {
    super(message);
    this.name = "LorxApiError";
  }
}

/** Where the API lives. Empty means the same origin as the page (`lorx serve` serves both). */
export const API_ORIGIN = process.env.NEXT_PUBLIC_LORX_API ?? "";

/** A client for one API origin. The browser sends the session cookie with every call. */
export function createLorxClient(origin: string = API_ORIGIN) {
  return createClient<paths>({ baseUrl: origin, credentials: "include" });
}

export const api = createLorxClient();

/** Returns `data`, or throws a LorxApiError carrying the server's code and request id. */
export function unwrap<T>(res: { data?: T; error?: unknown; response: Response }): T {
  if (res.data !== undefined && res.response.ok) return res.data;
  const body = (res.error ?? {}) as Partial<Schemas["ErrorBody"]>;
  const e = body.error;
  throw new LorxApiError(
    res.response.status,
    e?.code ?? "unknown",
    e?.message ?? `HTTP ${res.response.status}`,
    e?.request_id ?? res.response.headers.get("x-request-id") ?? "",
  );
}
