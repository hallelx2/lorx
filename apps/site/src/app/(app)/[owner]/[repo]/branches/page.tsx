// /{owner}/{repo}/branches?kind=tag&q=: every branch (or tag), with where it points.
import type { Metadata } from "next";
import { branchesPath } from "@/lib/paths";
import { gate, loadBranches } from "@/module/code/loaders.server";
import { BranchesView } from "@/module/code/views/BranchesView";

type Params = { owner: string; repo: string };
type Search = { kind?: string; q?: string };

export async function generateMetadata({ params, searchParams }: { params: Promise<Params>; searchParams: Promise<Search> }): Promise<Metadata> {
  const { owner, repo } = await params;
  const { kind } = await searchParams;
  return { title: `${kind === "tag" ? "Tags" : "Branches"} · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params, searchParams }: { params: Promise<Params>; searchParams: Promise<Search> }) {
  const { owner, repo } = await gate(params, branchesPath);
  const { kind, q } = await searchParams;
  const data = await loadBranches(owner, repo, kind === "tag" ? "tag" : "branch", q ?? "");
  return <BranchesView {...data} />;
}
