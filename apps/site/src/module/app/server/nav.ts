// What the sidebar shows of the signed-in account: its repositories, newest activity first, each
// with how its default branch's last run went, and how many runners it has. Cached per request, so
// the layout and the page it wraps ask the API once.
import "server-only";
import { cache } from "react";
import { createServerLorxClient } from "@/lib/api.server";
import type { Run } from "@/module/actions/format";
import { listAccountRepos, type Repo } from "./repos";
import { loadAccountRunners } from "./runners";

/** The sidebar lists this many; the rest are one click away on the repositories page. */
export const SIDEBAR_REPOS = 8;

export type NavRepo = { owner: string; name: string; defaultBranch: string; status: string | null };
export type NavData = { repos: NavRepo[]; total: number; runners: number | null };

export const accountRepos = cache(async (username: string): Promise<Repo[]> => (await listAccountRepos(username)) ?? []);
export const accountRunners = cache(loadAccountRunners);

/** The newest run on a repository's default branch, or null: none, or not readable. */
export const lastRunOnDefault = cache(async (owner: string, name: string, branch: string): Promise<Run | null> => {
  const client = await createServerLorxClient();
  const { data } = await client.GET("/api/v1/repos/{owner}/{repo}/runs", {
    params: { path: { owner, repo: name }, query: { branch, limit: 1 } },
  });
  return data?.items[0] ?? null;
});

const touched = (r: Repo) => Date.parse(r.updated_at) || 0;

/** Newest push first, as the sidebar and the repositories page order them. */
export const byActivity = (repos: Repo[]): Repo[] => repos.filter((r) => !r.deleted_at).sort((a, b) => touched(b) - touched(a) || a.name.localeCompare(b.name));

export const navData = cache(async (username: string): Promise<NavData> => {
  const [all, runners] = await Promise.all([accountRepos(username).then(byActivity), accountRunners()]);
  const repos = await Promise.all(
    all.slice(0, SIDEBAR_REPOS).map(async (r) => ({
      owner: r.owner.username,
      name: r.name,
      defaultBranch: r.default_branch,
      status: r.empty ? null : ((await lastRunOnDefault(r.owner.username, r.name, r.default_branch).catch(() => null))?.status ?? null),
    })),
  );
  return { repos, total: all.length, runners: runners.ok ? runners.data.length : null };
});
