import "server-only";
import type { components } from "@lorx/api";
import { createServerLorxClient } from "@/lib/api.server";
import { accountRuns } from "@/module/actions/data.server";
import type { Run } from "@/module/actions/format";
import { loadTokens } from "./home";
import { accountRepos, byActivity } from "./nav";

/** `run` is null when GitHub has started none, and "unread" when the runs could not be read. */
export type LinkedRepo = { owner: string; name: string; link: components["schemas"]["GithubLinkOut"]; run: Run | "unread" | null };
export type IntegrationsData = { linked: LinkedRepo[]; unread: string[]; repos: { owner: string; name: string }[]; tokens: Awaited<ReturnType<typeof loadTokens>> };

export async function loadIntegrations(username: string): Promise<IntegrationsData> {
  const repos = byActivity(await accountRepos(username)).filter((r) => r.viewer.can.includes("admin"));
  const client = await createServerLorxClient();
  const linked: Omit<LinkedRepo, "run">[] = [];
  const unread: string[] = [];
  let next = 0;
  const worker = async () => {
    while (next < repos.length) {
      const r = repos[next++];
      const path = { owner: r.owner.username, repo: r.name };
      const res = await client.GET("/api/v1/repos/{owner}/{repo}/github", { params: { path } }).catch(() => null);
      if (res?.data) linked.push({ owner: path.owner, name: r.name, link: res.data });
      else if (res?.response.status !== 404) unread.push(r.full_name);
    }
  };
  const [tokens] = await Promise.all([loadTokens(), ...Array.from({ length: Math.min(6, repos.length) }, worker)]);
  // Only linked repositories need their runs: the newest one GitHub started is the last delivery seen.
  const names = new Set(linked.map((l) => l.name));
  const runs = names.size ? await accountRuns(repos.filter((r) => names.has(r.name))) : [];
  const last = new Map(runs.map((r) => [`${r.owner}/${r.name}`, r.failed ? ("unread" as const) : (r.runs.find((x) => x.source.kind === "github") ?? null)]));
  linked.sort((a, b) => a.link.full_name.localeCompare(b.link.full_name));
  return { linked: linked.map((l) => ({ ...l, run: last.get(`${l.owner}/${l.name}`) ?? null })), unread, repos: repos.map((r) => ({ owner: r.owner.username, name: r.name })), tokens };
}
