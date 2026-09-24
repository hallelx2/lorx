// The Lorx API client for the web app, in the browser. Server components use
// `createServerLorxClient` from ./api.server instead: on the server a relative URL cannot be
// fetched and the visitor's cookie has to be forwarded by hand.
// Types come from packages/api (generated from the server's OpenAPI document); `import type`
// keeps them out of the bundle.
import createClient from "openapi-fetch";
import type { components, paths } from "@lorx/api";

export type Schemas = components["schemas"];

/** An error answer from the API, in its one shape: { error: { code, message, request_id, fields? } }. */
export class LorxApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    readonly requestId: string,
    /** For `validation_failed`: a message per field name. */
    readonly fields: Record<string, string> = {},
  ) {
    super(message);
    this.name = "LorxApiError";
  }
}

/** Where the API lives. Empty means the same origin as the page (`lorx serve` serves both). */
export const API_ORIGIN: string = process.env.NEXT_PUBLIC_LORX_API ?? "";

let csrfToken: Promise<string> | undefined;

/** This browser's CSRF token, fetched once (GET /auth/csrf also sets it as a cookie). */
function csrf(origin: string): Promise<string> {
  csrfToken ??= fetch(`${origin}/api/v1/auth/csrf`, { credentials: "include" })
    .then(async (r) => {
      const body = (await r.json().catch(() => null)) as { token?: string } | null;
      // An error answer (a rate limit, a proxy's 5xx) must not be cached as the token.
      if (!r.ok || !body?.token) throw new LorxApiError(r.status, "csrf_unavailable", "Couldn't reach Lorx. Try again.", r.headers.get("x-request-id") ?? "");
      return body.token;
    })
    .catch((e: unknown) => {
      csrfToken = undefined;
      throw e;
    });
  return csrfToken;
}

const UNSAFE_RETRY = new WeakMap<Request, Request>();

/**
 * A client for one API origin. The browser sends the session cookie with every call, and the
 * CSRF header with every unsafe one (the API refuses cookie-authenticated POST, PUT, PATCH and
 * DELETE without it). If the API refuses the token (the cookie was cleared, say in another
 * tab), the token is fetched again and the call retried once.
 */
export function createLorxClient(origin: string = API_ORIGIN) {
  const client = createClient<paths>({ baseUrl: origin, credentials: "include" });
  client.use({
    async onRequest({ request }) {
      if (["GET", "HEAD", "OPTIONS"].includes(request.method)) return request;
      request.headers.set("x-csrf-token", await csrf(origin));
      UNSAFE_RETRY.set(request, request.clone());
      return request;
    },
    async onResponse({ request, response }) {
      const retry = UNSAFE_RETRY.get(request);
      UNSAFE_RETRY.delete(request);
      if (!retry || response.status !== 403) return response;
      const body = (await response.clone().json().catch(() => null)) as { error?: { code?: string } } | null;
      if (body?.error?.code !== "csrf_failed") return response;
      csrfToken = undefined;
      retry.headers.set("x-csrf-token", await csrf(origin));
      return fetch(retry);
    },
  });
  return client;
}

let browserClient: ReturnType<typeof createLorxClient> | undefined;

/** The browser's client. Throws if called during server rendering. */
export function api() {
  if (typeof window === "undefined") {
    throw new Error("api() is for the browser; server components use createServerLorxClient() from @/lib/api.server");
  }
  browserClient ??= createLorxClient();
  return browserClient;
}

/**
 * Returns `data` (undefined for 204 and other empty successes), or throws a LorxApiError
 * carrying the server's code and request id.
 */
export function unwrap<T>(res: { data?: T; error?: unknown; response: Response }): T {
  if (res.response.ok) return res.data as T;
  const body = (res.error ?? {}) as Partial<Schemas["ErrorBody"]>;
  const e = body.error;
  throw new LorxApiError(
    res.response.status,
    e?.code ?? "unknown",
    e?.message ?? `HTTP ${res.response.status}`,
    e?.request_id ?? res.response.headers.get("x-request-id") ?? "",
    (e?.fields ?? {}) as Record<string, string>,
  );
}
