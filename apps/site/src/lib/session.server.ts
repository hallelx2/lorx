// Who is signed in, for server components. The page is the authority on access: middleware
// (src/proxy.ts) only checks that a session cookie is present, and layouts are not re-run on
// every navigation, so every gated page calls requireSession itself.
import "server-only";
import { cache } from "react";
import { headers } from "next/headers";
import { redirect } from "next/navigation";
import type { components } from "@lorx/api";
import { createServerLorxClient } from "./api.server";

export type Me = components["schemas"]["Me"];

/**
 * The signed-in account, or null. Asks the API, which checks the session cookie for real; once
 * per request, however many server components ask (the app layout and the page both do).
 */
export const currentUser = cache(async (): Promise<Me | null> => {
  const client = await createServerLorxClient();
  const { data, response } = await client.GET("/api/v1/me");
  if (response.status === 401) return null;
  if (!response.ok || !data) throw new Error(`GET /me answered ${response.status}`);
  return data;
});

/** Where a signed-out visitor is sent, coming back to `returnTo` afterwards. */
export function signInUrl(returnTo: string): string {
  return `/register?return=${encodeURIComponent(returnTo)}#signin`;
}

/** Set by src/proxy.ts on every app request: the path and query that were asked for. */
export const RETURN_HEADER = "x-lorx-return";

/**
 * The signed-in account; a signed-out visitor is sent to sign in and back to the page they
 * asked for, query included (/device?code=… must survive). `path` is the page's route: the
 * return address is only taken from the proxy's header when it is that route, so nothing a
 * client sends can choose where sign-in lands.
 */
export async function requireSession(path: string): Promise<Me> {
  const me = await currentUser();
  if (!me) {
    const asked = (await headers()).get(RETURN_HEADER) ?? "";
    const sameRoute = asked === path || asked.startsWith(`${path}?`);
    redirect(signInUrl(sameRoute ? asked : path));
  }
  return me;
}
