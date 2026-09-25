import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { requireSession } from "@/lib/session.server";
import { crConflictsPath } from "@/module/cr/format";
import { loadConflicts } from "@/module/cr/data";
import { CrConflictsView } from "@/module/cr/views/CrConflictsView";

type Props = { params: Promise<{ owner: string; repo: string; n: string }> };

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { owner, repo, n } = await params;
  return { title: `Resolve conflicts · #${n} · ${owner}/${repo} · Lorx` };
}

export default async function Page({ params }: Props) {
  const { owner, repo, n } = await params;
  const number = Number(n);
  if (!Number.isInteger(number) || number < 1) notFound();
  const here = crConflictsPath(owner, repo, number);
  await requireSession(here);
  const data = await loadConflicts(owner, repo, number, here);
  return <CrConflictsView {...data} />;
}
