// /{owner}/{repo}/settings/access: who can see it, and deleting it.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { gate } from "@/module/code/loaders.server";
import { getRepo } from "@/module/code/data.server";
import { AccessView } from "@/module/code/views/AccessView";

type Params = { owner: string; repo: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo } = await params;
  return { title: `Access · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params }: { params: Promise<Params> }) {
  const { owner, repo } = await gate(params);
  await requireSession(`/${owner}/${repo}/settings/access`);
  const r = await getRepo(owner, repo);
  return <AccessView repo={r} />;
}
