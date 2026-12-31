// Everything the home page shows, read from the API for the signed-in account. Each part loads
// on its own, so one failing endpoint leaves its own panel saying so.
import "server-only";
import { createServerLorxClient } from "@/lib/api.server";
import { accountRuns, type RepoRuns } from "@/module/actions/data.server";
import { settle, unreachable, type Loaded, type Token } from "./account";
import { accountCrs, type AccountCrs } from "./change-requests";
import { accountRepos, accountRunners, byActivity } from "./nav";
import type { Repo } from "./repos";
import type { Runner } from "../components/runners/RunnersPanel";

export type HomeData = { repos: Repo[]; runs: RepoRuns[]; crs: AccountCrs; runners: Loaded<Runner[]>; tokens: Loaded<Token[]> };

export async function loadTokens(): Promise<Loaded<Token[]>> {
  const client = await createServerLorxClient();
  return client.GET("/api/v1/user/tokens").then((r) => settle(r, (d) => d.items), unreachable<Token[]>);
}

export async function loadHome(username: string): Promise<HomeData> {
  const repos = byActivity(await accountRepos(username));
  const [runs, crs, runners, tokens] = await Promise.all([accountRuns(repos), accountCrs(repos, "open"), accountRunners(), loadTokens()]);
  return { repos, runs, crs, runners, tokens };
}
