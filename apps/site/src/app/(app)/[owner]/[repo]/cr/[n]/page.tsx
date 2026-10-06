import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { currentUser } from "@/lib/session.server";
import { crPath } from "@/lib/paths";
import { loadDetail } from "@/module/cr/data";
import { CrDetailView } from "@/module/cr/views/CrDetailView";
import { loadReview, runsOnCommit } from "@/module/review/data.server";

type Props = { params: Promise<{ owner: string; repo: string; n: string }>; searchParams: Promise<Record<string, string | string[] | undefined>> };

const num = (v: string | string[] | undefined) => {
  const s = Array.isArray(v) ? v[0] : v;
  const n = Number(s);
  return s && Number.isInteger(n) && n > 0 ? n : undefined;
};

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { owner, repo, n } = await params;
  return { title: `#${n} · ${owner}/${repo} · Lorx` };
}

export default async function Page({ params, searchParams }: Props) {
  const { owner, repo, n } = await params;
  const number = num(n);
  if (!number) notFound();
  const sp = await searchParams;
  const here = crPath(owner, repo, number);
  // Open to signed-out visitors: the API shows a public repository's change requests to anyone
  // and a private one's to its members; only acting needs a session.
  const me = await currentUser().catch(() => null);
  const fq = { revision: num(sp.revision), since: num(sp.since) };
  const data = await loadDetail(owner, repo, number, fq, here);
  // The Review tab (HAL-2270): the engine's report for where the head left its base and the head,
  // the same `bit review` prints, and the CI runs on the head.
  const { cr } = data;
  const missing = cr.head.deleted
    ? "The head branch was deleted, so there is no head to review."
    : !cr.merge_base
      ? "The head and its base share no history, so there is no point to compare from."
      : undefined;
  const [result, runs] = await Promise.all([
    missing ? null : loadReview(owner, repo, cr.head.sha, cr.merge_base),
    runsOnCommit(owner, repo, cr.head.ref, cr.head.sha),
  ]);
  return <CrDetailView {...data} me={me?.username ?? null} fq={fq} review={{ result, missing, runs, now: Date.now() }} />;
}
