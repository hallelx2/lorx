// Wired to the API (see src/lib/data-source.ts), so no longer generated: scripts/convert.mjs
// leaves a route file alone once it stops starting with its GENERATED banner.
//
// /actions?repo=owner/name&status=: the Actions dashboard across the signed-in account's
// repositories (HAL-1727, HAL-1749), in the design's layout. Each repository's own page is
// /{owner}/{repo}/actions.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { listAccountRepos } from "@/module/app/server/repos";
import { accountRuns, STATUS_FILTERS, type StatusFilter } from "@/module/actions/data.server";
import { ActionsHomeView } from "@/module/actions/views/ActionsHomeView";

export const metadata: Metadata = { title: "Actions · Lorx" };

type Search = { repo?: string; status?: string };

export default async function Page({ searchParams }: { searchParams: Promise<Search> }) {
  const me = await requireSession("/actions");
  const search = await searchParams;
  const repos = (await listAccountRepos(me.username)) ?? [];
  const query = {
    repo: search.repo || undefined,
    status: STATUS_FILTERS.includes(search.status as StatusFilter) ? (search.status as StatusFilter) : undefined,
  };
  return <ActionsHomeView repos={await accountRuns(repos)} query={query} now={Date.now()} />;
}
