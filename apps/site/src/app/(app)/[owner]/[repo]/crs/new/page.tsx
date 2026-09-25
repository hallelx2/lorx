import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { crNewPath } from "@/module/cr/format";
import { loadNew } from "@/module/cr/data";
import { CrNewView } from "@/module/cr/views/CrNewView";

type Props = { params: Promise<{ owner: string; repo: string }>; searchParams: Promise<Record<string, string | string[] | undefined>> };

const one = (v: string | string[] | undefined) => (Array.isArray(v) ? v[0] : v)?.trim() || undefined;

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { owner, repo } = await params;
  return { title: `Open a change request · ${owner}/${repo} · Lorx` };
}

export default async function Page({ params, searchParams }: Props) {
  const { owner, repo } = await params;
  const sp = await searchParams;
  const base = one(sp.base);
  const head = one(sp.head);
  const here = crNewPath(owner, repo, base, head);
  await requireSession(here);
  const data = await loadNew(owner, repo, base, head, here);
  return <CrNewView {...data} />;
}
