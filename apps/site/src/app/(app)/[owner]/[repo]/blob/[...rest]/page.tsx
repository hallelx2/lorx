// /{owner}/{repo}/blob/{ref}/{path}: one file, as code, blame (?view=blame) or, for markdown, a preview.
import type { Metadata } from "next";
import { notFound, redirect } from "next/navigation";
import { blobPath } from "@/lib/paths";
import { gate, loadBlob } from "@/module/code/loaders.server";
import { BlobView } from "@/module/code/views/BlobView";

type Params = { owner: string; repo: string; rest: string[] };
type Search = { view?: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo, rest } = await params;
  return { title: `${rest.slice(1).map(decodeURIComponent).join("/")} · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params, searchParams }: { params: Promise<Params>; searchParams: Promise<Search> }) {
  const { rest } = await params;
  const search = await searchParams;
  const { owner, repo } = await gate(params, (o, r) => blobPath(o, r, rest[0] ?? "", rest.slice(1).join("/")), search);
  const { view } = search;
  const l = await loadBlob(owner, repo, rest, view);
  if (l.kind === "missing") notFound();
  if (l.kind !== "view") redirect(l.kind === "redirect" ? l.to : `/${owner}/${repo}`);
  return <BlobView {...l.props} />;
}
