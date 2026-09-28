// /{owner}/{repo}/actions?workflow=&status=&branch=&trigger=&before=: the repository's runs (HAL-1727).
import type { Metadata } from "next";
import { actionsPath } from "@/lib/paths";
import { gate } from "@/module/code/loaders.server";
import { getRepo } from "@/module/code/data.server";
import { listRuns, recentRuns, STATUS_FILTERS, TRIGGERS, type RunsQuery, type StatusFilter, type TriggerFilter } from "@/module/actions/data.server";
import { RunsView } from "@/module/actions/views/RunsView";

type Params = { owner: string; repo: string };
type Search = { workflow?: string; status?: string; branch?: string; trigger?: string; before?: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo } = await params;
  return { title: `Actions · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params, searchParams }: { params: Promise<Params>; searchParams: Promise<Search> }) {
  const search = await searchParams;
  const { owner, repo } = await gate(params, actionsPath, search);
  const query: RunsQuery = {
    workflow: search.workflow || undefined,
    status: STATUS_FILTERS.includes(search.status as StatusFilter) ? (search.status as StatusFilter) : undefined,
    branch: search.branch || undefined,
    trigger: TRIGGERS.includes(search.trigger as TriggerFilter) ? (search.trigger as TriggerFilter) : undefined,
    before: /^\d+$/.test(search.before ?? "") ? Number(search.before) : undefined,
  };
  const [r, page, recent] = await Promise.all([getRepo(owner, repo), listRuns(owner, repo, query), recentRuns(owner, repo)]);
  return <RunsView repo={r} page={page} recent={recent} query={query} now={Date.now()} />;
}
