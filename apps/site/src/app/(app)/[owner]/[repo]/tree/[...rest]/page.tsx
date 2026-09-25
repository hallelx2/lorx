// /{owner}/{repo}/tree/{ref}/{path}: a directory at a branch, tag or commit.
import type { Metadata } from "next";
import { notFound, redirect } from "next/navigation";
import { treePath } from "@/lib/paths";
import { gate, loadTreeAt } from "@/module/code/loaders.server";
import { TreeView } from "@/module/code/views/TreeView";

type Params = { owner: string; repo: string; rest: string[] };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo, rest } = await params;
  return { title: `${rest.map(decodeURIComponent).join("/")} · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params }: { params: Promise<Params> }) {
  const { rest } = await params;
  const { owner, repo } = await gate(params, (o, r) => treePath(o, r, rest.join("/")));
  const l = await loadTreeAt(owner, repo, rest);
  if (l.kind === "missing") notFound();
  if (l.kind !== "view") redirect(l.kind === "redirect" ? l.to : `/${owner}/${repo}`);
  return <TreeView {...l.props} />;
}
