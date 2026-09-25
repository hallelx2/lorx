// /{owner}/{repo}/compare/{base}...{head}: what head adds since it left base, and opening a
// change request for it. /compare alone offers the pickers with the default branch as base.
import type { Metadata } from "next";
import { redirect } from "next/navigation";
import { repoPath } from "@/lib/paths";
import { gate, loadCompare } from "@/module/code/loaders.server";
import { CompareView } from "@/module/code/views/CompareView";

type Params = { owner: string; repo: string; spec?: string[] };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo, spec } = await params;
  const what = spec?.length ? `${spec.map(decodeURIComponent).join("/")} · ` : "";
  return { title: `Compare ${what}${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params, searchParams }: { params: Promise<Params>; searchParams: Promise<{ file?: string }> }) {
  const { spec } = await params;
  const search = await searchParams;
  const { owner, repo } = await gate(params, (o, r) => `${repoPath(o, r)}/compare${spec?.length ? `/${spec.join("/")}` : ""}`, search);
  const { file } = search;
  const l = await loadCompare(owner, repo, spec, file);
  if (l.kind !== "view") redirect(l.kind === "redirect" ? l.to : repoPath(owner, repo));
  return <CompareView {...l.props} />;
}
