// Open and settled change requests across an account's repositories. The API lists them per
// repository, so this reads each one's newest page; a repository that cannot be read is named.
import "server-only";
import { cache } from "react";
import { createServerLorxClient } from "@/lib/api.server";
import type { CrSummary } from "@/module/cr/types";
import type { Repo } from "./repos";

export type AccountCr = { cr: CrSummary; owner: string; repo: string };
export type AccountCrs = { items: AccountCr[]; open: number; failed: string[] };

/** Newest first, six repositories at a time; `state` as the API takes it. */
export const accountCrs = cache(async (repos: Repo[], state: "open" | "merged" | "closed"): Promise<AccountCrs> => {
  const client = await createServerLorxClient();
  const live = repos.filter((r) => !r.empty && !r.deleted_at);
  const out: AccountCrs = { items: [], open: 0, failed: [] };
  let next = 0;
  const worker = async () => {
    while (next < live.length) {
      const r = live[next++];
      const res = await client
        .GET("/api/v1/repos/{owner}/{repo}/crs", { params: { path: { owner: r.owner.username, repo: r.name }, query: { state, limit: 50 } } })
        .catch(() => null);
      if (!res?.data) {
        out.failed.push(r.full_name);
        continue;
      }
      out.open += Number(res.data.totals.open);
      for (const cr of res.data.items) out.items.push({ cr, owner: r.owner.username, repo: r.name });
    }
  };
  await Promise.all(Array.from({ length: Math.min(6, live.length) }, worker));
  out.items.sort((a, b) => b.cr.updated_at.localeCompare(a.cr.updated_at));
  return out;
});
