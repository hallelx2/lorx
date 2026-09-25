// /{owner}/{repo}/commit/{sha}?file=: one commit, its message, signature and diff.
import type { Metadata } from "next";
import { commitPath } from "@/lib/paths";
import { gate, loadCommit } from "@/module/code/loaders.server";
import { CommitView } from "@/module/code/views/CommitView";

type Params = { owner: string; repo: string; sha: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo, sha } = await params;
  return { title: `Commit ${sha.slice(0, 7)} · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params, searchParams }: { params: Promise<Params>; searchParams: Promise<{ file?: string }> }) {
  const { sha } = await params;
  const search = await searchParams;
  const { owner, repo } = await gate(params, (o, r) => commitPath(o, r, sha), search);
  const { file } = search;
  const { repo: r, detail } = await loadCommit(owner, repo, sha, file);
  return <CommitView repo={r} detail={detail} />;
}
