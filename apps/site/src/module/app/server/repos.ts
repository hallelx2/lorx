// Repository data for server components: an account's repositories as the viewer may see them,
// and when each was last pushed to. Plain values go to the views; nothing here reaches the
// browser.
import "server-only";
import type { components } from "@lorx/api";
import { createServerLorxClient } from "@/lib/api.server";

export type Repo = components["schemas"]["RepoOut"];

/** One push to one ref, as the repository's ref history records it. */
export type Push = {
  repo: string;
  owner: string;
  name: string;
  ref: string;
  pusher: string | null;
  at: string;
  before: string;
  after: string;
  forced: boolean;
  pushId: string;
};

/** Every ref update one `git push` made to one repository. */
export type PushGroup = { pushId: string; repo: string; owner: string; name: string; pusher: string | null; at: string; updates: Push[] };

/** A repository with its latest push (null: nothing pushed yet, or no history to read). */
export type RepoWithPush = Repo & { lastPush: Push | null };

const ZERO = /^0+$/;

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

/** Runs `fn` over `items`, at most `limit` at a time, keeping the order. */
async function mapLimit<T, R>(items: T[], limit: number, fn: (t: T) => Promise<R>): Promise<R[]> {
  const out = new Array<R>(items.length);
  let next = 0;
  const worker = async () => {
    while (next < items.length) {
      const i = next++;
      out[i] = await fn(items[i]);
    }
  };
  await Promise.all(Array.from({ length: Math.min(limit, items.length) }, worker));
  return out;
}

/**
 * The applied pushes of one repository, newest first. A repository whose history cannot be read
 * (a transient error) answers an empty list rather than failing the whole page.
 */
async function pushesOf(client: Awaited<ReturnType<typeof createServerLorxClient>>, repo: Repo, limit: number): Promise<Push[]> {
  if (repo.empty) return [];
  const { data, response } = await client.GET("/api/v1/repos/{owner}/{repo}/refs/history", {
    params: { path: { owner: repo.owner.username, repo: repo.name }, query: { limit } },
  });
  if (!response.ok || !data) return [];
  return data.items
    .filter((u) => u.status === "applied")
    .map((u) => ({
      repo: repo.full_name,
      owner: repo.owner.username,
      name: repo.name,
      ref: u.ref,
      pusher: u.pusher ?? null,
      at: u.created_at,
      before: u.before,
      after: u.after,
      forced: u.forced,
      pushId: u.push_id,
    }));
}

/**
 * Each repository with its latest push, plus the most recent pushes across all of them (for an
 * activity list), newest first.
 */
export async function withPushes(repos: Repo[], recent = 0): Promise<{ repos: RepoWithPush[]; pushes: PushGroup[] }> {
  const client = await createServerLorxClient();
  const per = await mapLimit(repos, 8, (r) => pushesOf(client, r, recent ? 30 : 5));
  const withLast = repos.map((r, i) => ({ ...r, lastPush: per[i][0] ?? null }));
  if (!recent) return { repos: withLast, pushes: [] };
  // One entry per push: a push that created six branches is one thing that happened.
  const groups = new Map<string, PushGroup>();
  for (const p of per.flat()) {
    const g = groups.get(p.pushId);
    if (g) {
      g.updates.push(p);
      if (p.at > g.at) g.at = p.at;
    } else {
      groups.set(p.pushId, { pushId: p.pushId, repo: p.repo, owner: p.owner, name: p.name, pusher: p.pusher, at: p.at, updates: [p] });
    }
  }
  const pushes = [...groups.values()].sort((a, b) => b.at.localeCompare(a.at)).slice(0, recent);
  for (const g of pushes) g.updates.sort((a, b) => a.ref.localeCompare(b.ref));
  return { repos: withLast, pushes };
}

/** `refs/heads/main` → `main`, `refs/tags/v1` → `v1`. */
export function shortRef(ref: string): string {
  return ref.replace(/^refs\/(heads|tags)\//, "");
}

/** What a push did to its ref, in words. */
export function pushVerb(p: Push): string {
  const tag = p.ref.startsWith("refs/tags/");
  if (ZERO.test(p.before)) return tag ? "tagged" : "created";
  if (ZERO.test(p.after)) return tag ? "deleted the tag" : "deleted";
  return p.forced ? "force-pushed to" : "pushed to";
}
