// /{owner}/{repo}/actions/workflows: the workflow files on the default branch (HAL-1727).
import type { Metadata } from "next";
import { workflowsPath } from "@/lib/paths";
import { gate } from "@/module/code/loaders.server";
import { getRepo } from "@/module/code/data.server";
import { listWorkflows, recentRuns } from "@/module/actions/data.server";
import { WorkflowsView } from "@/module/actions/views/WorkflowsView";

type Params = { owner: string; repo: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo } = await params;
  return { title: `Workflows · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params }: { params: Promise<Params> }) {
  const { owner, repo } = await gate(params, workflowsPath);
  const r = await getRepo(owner, repo);
  const [workflows, recent] = r.empty
    ? [[], []]
    : await Promise.all([listWorkflows(owner, repo, r.default_branch), recentRuns(owner, repo)]);
  return <WorkflowsView repo={r} workflows={workflows} recent={recent} now={Date.now()} />;
}
