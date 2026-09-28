// /{owner}/{repo}/actions/runs/{n}?job=: one run, its jobs and a job's log (HAL-1727).
import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { runPath } from "@/lib/paths";
import { gate } from "@/module/code/loaders.server";
import { getRepo } from "@/module/code/data.server";
import { getRun } from "@/module/actions/data.server";
import { RunView } from "@/module/actions/views/RunView";

type Params = { owner: string; repo: string; n: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo, n } = await params;
  return { title: `Run #${decodeURIComponent(n)} · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params, searchParams }: { params: Promise<Params>; searchParams: Promise<{ job?: string }> }) {
  const { n } = await params;
  const { job } = await searchParams;
  if (!/^\d+$/.test(n)) notFound();
  const { owner, repo } = await gate(params, (o, r) => runPath(o, r, n));
  const [r, run] = await Promise.all([getRepo(owner, repo), getRun(owner, repo, Number(n))]);
  return <RunView repo={r} run={run} job={job ?? null} now={Date.now()} />;
}
