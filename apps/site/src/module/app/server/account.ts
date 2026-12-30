// Account settings data for server components: the signed-in account's tokens, SSH keys,
// sign-in methods and security log, read from lorx-server with the visitor's cookie. Each part
// loads on its own, so one failing endpoint shows its own error instead of taking the page down.
import "server-only";
import type { components } from "@lorx/api";
import { createServerLorxClient } from "@/lib/api.server";

type S = components["schemas"];
export type Token = S["TokenOut"];
export type SshKey = S["KeyOut"];
export type Identity = S["IdentityOut"];
export type SecurityEvent = S["SecurityEvent"];

/** A part of the page: its data, or why it could not be read. */
export type Loaded<T> = { ok: true; data: T } | { ok: false; message: string; requestId: string };

/** A repository the account may scope a token to (one it administers). */
export type ScopeRepo = { fullName: string; visibility: string };

export type AccountData = {
  tokens: Loaded<Token[]>;
  keys: Loaded<SshKey[]>;
  identities: Loaded<Identity[]>;
  events: Loaded<{ items: SecurityEvent[]; nextCursor: string | null }>;
  githubSignIn: boolean;
  googleSignIn: boolean;
  scopeRepos: Loaded<ScopeRepo[]>;
};

type Answer<T> = { data?: T; error?: unknown; response: Response };

export function settle<T, U>(res: Answer<T>, pick: (d: T) => U): Loaded<U> {
  if (res.response.ok && res.data !== undefined) return { ok: true, data: pick(res.data) };
  const e = (res.error as Partial<S["ErrorBody"]> | undefined)?.error;
  return {
    ok: false,
    message: e?.message ?? `Lorx answered ${res.response.status}.`,
    requestId: e?.request_id ?? res.response.headers.get("x-request-id") ?? "",
  };
}

export const unreachable = <T,>(): Loaded<T> => ({ ok: false, message: "Lorx isn't answering right now. Reload to try again.", requestId: "" });

/** Every repository `username` administers, following the cursor to the end. */
async function adminRepos(username: string): Promise<Loaded<ScopeRepo[]>> {
  const client = await createServerLorxClient();
  const out: ScopeRepo[] = [];
  let cursor: string | undefined;
  for (let page = 0; page < 50; page++) {
    const res = await client.GET("/api/v1/users/{username}/repos", {
      params: { path: { username }, query: { limit: 100, ...(cursor ? { cursor } : {}) } },
    });
    const got = settle(res, (d) => d);
    if (!got.ok) return got;
    for (const r of got.data.items) {
      if (!r.deleted_at && r.viewer.can.includes("admin")) out.push({ fullName: r.full_name, visibility: r.visibility });
    }
    if (!got.data.next_cursor) break;
    cursor = got.data.next_cursor;
  }
  return { ok: true, data: out };
}

/** Everything /settings/account shows beyond the account itself (which comes from /me). */
export async function loadAccountSettings(username: string): Promise<AccountData> {
  const client = await createServerLorxClient();
  const [tokens, keys, identities, events, providers, scopeRepos] = await Promise.all([
    client.GET("/api/v1/user/tokens").then((r) => settle(r, (d) => d.items), unreachable<Token[]>),
    client.GET("/api/v1/user/keys").then((r) => settle(r, (d) => d.items), unreachable<SshKey[]>),
    client.GET("/api/v1/user/identities").then((r) => settle(r, (d) => d.items), unreachable<Identity[]>),
    client
      .GET("/api/v1/user/security-events", { params: { query: { limit: 20 } } })
      .then((r) => settle(r, (d) => ({ items: d.items, nextCursor: d.next_cursor ?? null })), unreachable<{ items: SecurityEvent[]; nextCursor: string | null }>),
    client.GET("/api/v1/auth/providers").then((r) => settle(r, (d) => d), unreachable<{ github: boolean; google: boolean }>),
    adminRepos(username).catch(unreachable<ScopeRepo[]>),
  ]);
  return {
    tokens,
    keys,
    identities,
    events,
    githubSignIn: providers.ok && providers.data.github,
    googleSignIn: providers.ok && providers.data.google,
    scopeRepos,
  };
}

/**
 * Where git over HTTPS lives, for the hint beside a new token: LORX_GIT_ORIGIN when set,
 * otherwise the API's host with a leading `api.` swapped for `git.` (as lorx.space is laid out),
 * otherwise the API origin itself (`lorx serve` serves git and the API on one host).
 */
export function gitHttpsOrigin(): string {
  const set = process.env.LORX_GIT_ORIGIN?.trim();
  if (set && /^https?:\/\//.test(set)) return set.replace(/\/+$/, "");
  try {
    const u = new URL((process.env.LORX_API_ORIGIN ?? process.env.NEXT_PUBLIC_LORX_API ?? "").replace(/\/+$/, ""));
    if (u.hostname.startsWith("api.")) u.hostname = `git.${u.hostname.slice(4)}`;
    return u.origin;
  } catch {
    return "";
  }
}
