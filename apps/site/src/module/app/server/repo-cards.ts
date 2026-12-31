// A repository as its card draws it: its main language, the last run on its default branch and
// whether a GitHub repository is linked.
import "server-only";
import { createServerLorxClient } from "@/lib/api.server";
import { getStats } from "@/module/code/data.server";
import type { Run } from "@/module/actions/format";
import { accountRepos, byActivity, lastRunOnDefault } from "./nav";
import type { Repo } from "./repos";

export type RepoCard = { repo: Repo; language: string | null; run: Run | null; github: string | null };

/** Cards read this many repositories in full; the rest list what the repository itself says. */
const DETAILED = 60;

export async function cardsOf(repos: Repo[]): Promise<RepoCard[]> {
  const client = await createServerLorxClient();
  const out: RepoCard[] = repos.map((repo) => ({ repo, language: null, run: null, github: null }));
  let next = 0;
  const worker = async () => {
    while (next < Math.min(out.length, DETAILED)) {
      const card = out[next++];
      const { repo } = card;
      const owner = repo.owner.username;
      const [stats, run, link] = await Promise.all([
        repo.empty ? null : getStats(owner, repo.name, repo.default_branch).catch(() => null),
        repo.empty ? null : lastRunOnDefault(owner, repo.name, repo.default_branch).catch(() => null),
        repo.viewer.can.includes("admin")
          ? client.GET("/api/v1/repos/{owner}/{repo}/github", { params: { path: { owner, repo: repo.name } } }).catch(() => null)
          : null,
      ]);
      card.language = stats?.languages?.[0]?.name ?? null;
      card.run = run;
      card.github = link?.data?.full_name ?? null;
    }
  };
  await Promise.all(Array.from({ length: Math.min(6, out.length) }, worker));
  return out;
}

export const loadCards = async (username: string): Promise<RepoCard[]> => cardsOf(byActivity(await accountRepos(username)));
