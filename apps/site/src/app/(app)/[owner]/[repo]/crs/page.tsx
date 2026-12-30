import type { Metadata } from "next";
import { currentUser } from "@/lib/session.server";
import { crsPath } from "@/lib/paths";
import { recentRuns } from "@/module/actions/data.server";
import { loadList } from "@/module/cr/data";
import { LIST_STATES, SORTS, type ListState, type Sort } from "@/module/cr/types";
import { CrListView } from "@/module/cr/views/CrListView";

type Props = { params: Promise<{ owner: string; repo: string }>; searchParams: Promise<Record<string, string | string[] | undefined>> };

const one = (v: string | string[] | undefined) => (Array.isArray(v) ? v[0] : v)?.trim() || undefined;

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { owner, repo } = await params;
  return { title: `Change requests · ${owner}/${repo} · Lorx` };
}

export default async function Page({ params, searchParams }: Props) {
  const { owner, repo } = await params;
  const sp = await searchParams;
  const here = crsPath(owner, repo);
  // Open to signed-out visitors, like the repository itself.
  const me = await currentUser().catch(() => null);
  const state = (LIST_STATES as readonly string[]).includes(one(sp.state) ?? "") ? (one(sp.state) as ListState) : "open";
  const sort = (one(sp.sort) ?? "") in SORTS ? (one(sp.sort) as Sort) : "new";
  const query = { state, sort, author: one(sp.author), q: one(sp.q), cursor: one(sp.cursor) };
  const { repo: r, list } = await loadList(owner, repo, query, here);
  // The CI column is extra: without runs, the list still stands.
  const runs = r.empty ? [] : await recentRuns(r.owner.username, r.name).catch(() => []);
  return <CrListView repo={r} list={list} runs={runs} query={query} me={me?.username ?? null} />;
}
