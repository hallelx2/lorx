// The Lorx API client for the mobile app. Types come from packages/api (generated from the
// server's OpenAPI document). Pure TypeScript: nothing here imports react-native, so the same
// module runs in the app and in scripts/api-smoke.ts.
import createClient, { type Middleware } from "openapi-fetch";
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

/** The default server; each signed-in account carries its own (self-hosted servers too). */
export const DEFAULT_SERVER: string = process.env.EXPO_PUBLIC_LORX_API ?? "https://lorx.dev";

export type ClientOptions = {
  /** The server's origin, e.g. https://lorx.dev or a self-hosted base URL. */
  baseUrl: string;
  /** The account's current access token, if signed in. */
  getAccessToken?: () => string | null | undefined | Promise<string | null | undefined>;
};

/** A client for one server and one account: bearer auth, as native apps use. */
export function createLorxClient({ baseUrl, getAccessToken }: ClientOptions) {
  const client = createClient<paths>({ baseUrl: baseUrl.replace(/\/+$/, "") });
  if (getAccessToken) {
    const auth: Middleware = {
      async onRequest({ request }) {
        const token = await getAccessToken();
        if (token) request.headers.set("Authorization", `Bearer ${token}`);
        return request;
      },
    };
    client.use(auth);
  }
  return client;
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
  );
}
