// /{owner}/{repo}/settings/runners: the repository's runners (HAL-1612), live on the API.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { gate } from "@/module/code/loaders.server";
import { getRepo } from "@/module/code/data.server";
import { RepoRunnersView } from "@/module/code/views/RepoRunnersView";
import { loadRepoRunners } from "@/module/app/server/runners";
import type { Loaded, Runner } from "@/module/app/components/runners/RunnersPanel";

type Params = { owner: string; repo: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo } = await params;
  return { title: `Runners · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params }: { params: Promise<Params> }) {
  const { owner, repo } = await gate(params);
  const me = await requireSession(`/${owner}/${repo}/settings/runners`);
  const r = await getRepo(owner, repo);
  // Only admins may list a repository's runners; everyone else gets the page's explanation.
  const runners: Loaded<Runner[]> = r.viewer.can.includes("admin")
    ? await loadRepoRunners(owner, repo)
    : { ok: true, data: [] };
  return <RepoRunnersView repo={r} runners={runners} viewer={me.username} />;
}
