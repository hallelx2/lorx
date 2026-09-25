// /{owner}/{repo}: the repository's home, the default branch's root with its README and About.
import type { Metadata } from "next";
import { notFound, redirect } from "next/navigation";
import { gate, loadTree } from "@/module/code/loaders.server";
import { TreeView } from "@/module/code/views/TreeView";
import { EmptyRepoView } from "@/module/code/views/EmptyRepoView";

type Params = { owner: string; repo: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo } = await params;
  return { title: `${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params }: { params: Promise<Params> }) {
  const { owner, repo } = await gate(params);
  const l = await loadTree(owner, repo, undefined, "", true);
  if (l.kind === "redirect") redirect(l.to);
  if (l.kind === "empty") return <EmptyRepoView repo={l.repo} />;
  if (l.kind === "missing") notFound();
  return <TreeView {...l.props} />;
}
