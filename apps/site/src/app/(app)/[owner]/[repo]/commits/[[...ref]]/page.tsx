// /{owner}/{repo}/commits/{ref}?path=&cursor=: a ref's history, paged, optionally for one path.
import type { Metadata } from "next";
import { redirect } from "next/navigation";
import { commitsPath } from "@/lib/paths";
import { gate, loadCommits } from "@/module/code/loaders.server";
import { CommitsView } from "@/module/code/views/CommitsView";

type Params = { owner: string; repo: string; ref?: string[] };
type Search = { path?: string; cursor?: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo, ref } = await params;
  const on = ref?.length ? ` on ${ref.map(decodeURIComponent).join("/")}` : "";
  return { title: `History${on} · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params, searchParams }: { params: Promise<Params>; searchParams: Promise<Search> }) {
  const { ref } = await params;
  const search = await searchParams;
  const { owner, repo } = await gate(params, (o, r) => commitsPath(o, r, (ref ?? []).join("/")), search);
  const l = await loadCommits(owner, repo, ref, search);
  if (l.kind !== "view") redirect(l.kind === "redirect" ? l.to : `/${owner}/${repo}`);
  return <CommitsView {...l.props} />;
}
