// /{owner}/{repo}/settings/github: the GitHub repository whose CI runs here.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { gate } from "@/module/code/loaders.server";
import { getRepo } from "@/module/code/data.server";
import { loadGithubLink } from "@/module/code/settings.server";
import { GithubLinkView } from "@/module/code/views/GithubLinkView";

type Params = { owner: string; repo: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo } = await params;
  return { title: `GitHub link · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params }: { params: Promise<Params> }) {
  const { owner, repo } = await gate(params);
  const me = await requireSession(`/${owner}/${repo}/settings/github`);
  const r = await getRepo(owner, repo);
  return <GithubLinkView repo={r} link={r.viewer.can.includes("admin") ? await loadGithubLink(owner, repo) : null} mine={r.owner.username === me.username} />;
}
