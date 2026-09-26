// An account's contributions and activity for server components (HAL-1597): the year's
// calendar, the repositories most recently committed to, and the feed. Both are secondary to
// the pages that show them, so a failed read leaves the section saying so rather than failing
// the page.
import "server-only";
import type { components } from "@lorx/api";
import { createServerLorxClient } from "@/lib/api.server";

export type Contributions = components["schemas"]["Contributions"];
export type ActivityItem = components["schemas"]["ActivityItem"];
export type Activity = components["schemas"]["Activity"];

/** A year of contributions ending today (UTC), or null when the API could not answer. */
export async function getContributions(username: string): Promise<Contributions | null> {
  try {
    const client = await createServerLorxClient();
    const res = await client.GET("/api/v1/users/{username}/contributions", {
      params: { path: { username } },
    });
    if (!res.response.ok || !res.data) {
      console.warn(`GET contributions for ${username}: ${res.response.status}`);
      return null;
    }
    return res.data;
  } catch (e) {
    console.warn(`GET contributions for ${username}:`, e);
    return null;
  }
}

/** The newest activity, `limit` items, or null when the API could not answer. */
export async function getActivity(username: string, limit = 20, before?: string): Promise<Activity | null> {
  try {
    const client = await createServerLorxClient();
    const res = await client.GET("/api/v1/users/{username}/activity", {
      params: { path: { username }, query: { limit, before } },
    });
    if (!res.response.ok || !res.data) {
      console.warn(`GET activity for ${username}: ${res.response.status}`);
      return null;
    }
    return res.data;
  } catch (e) {
    console.warn(`GET activity for ${username}:`, e);
    return null;
  }
}
