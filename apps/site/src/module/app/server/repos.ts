// An account's repositories as the viewer may see them, for server components.
import "server-only";
import type { components } from "@lorx/api";
import { createServerLorxClient } from "@/lib/api.server";

export type Repo = components["schemas"]["RepoOut"];

/**
 * Every repository of `username` the viewer may see, newest first, following the cursor to the
 * end. `null` when there is no such account (the API's 404).
 */
export async function listAccountRepos(username: string): Promise<Repo[] | null> {
  const client = await createServerLorxClient();
  const all: Repo[] = [];
  let cursor: string | undefined;
  // A hard ceiling so a server that kept handing out cursors could not loop forever.
  for (let page = 0; page < 50; page++) {
    const { data, response } = await client.GET("/api/v1/users/{username}/repos", {
      params: { path: { username }, query: { limit: 100, ...(cursor ? { cursor } : {}) } },
    });
    if (response.status === 404) return null;
    if (!response.ok || !data) throw new Error(`GET /users/${username}/repos answered ${response.status}`);
    all.push(...data.items);
    if (!data.next_cursor) break;
    cursor = data.next_cursor;
  }
  return all;
}
