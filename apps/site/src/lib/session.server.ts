// Who is signed in, for server components. The page is the authority on access: middleware
// (src/proxy.ts) only checks that a session cookie is present, and layouts are not re-run on
// every navigation, so every gated page calls requireSession itself.
import "server-only";
import { redirect } from "next/navigation";
import type { components } from "@lorx/api";
import { createServerLorxClient } from "./api.server";

export type Me = components["schemas"]["Me"];

/** The signed-in account, or null. Asks the API, which checks the session cookie for real. */
export async function currentUser(): Promise<Me | null> {
  const client = await createServerLorxClient();
  const { data, response } = await client.GET("/api/v1/me");
  if (response.status === 401) return null;
  if (!response.ok || !data) throw new Error(`GET /me answered ${response.status}`);
  return data;
}

/** Where a signed-out visitor is sent, coming back to `returnTo` afterwards. */
export function signInUrl(returnTo: string): string {
  return `/register?return=${encodeURIComponent(returnTo)}#signin`;
}

/** The signed-in account; a signed-out visitor is sent to sign in and back to `path`. */
export async function requireSession(path: string): Promise<Me> {
  const me = await currentUser();
  if (!me) redirect(signInUrl(path));
  return me;
}
