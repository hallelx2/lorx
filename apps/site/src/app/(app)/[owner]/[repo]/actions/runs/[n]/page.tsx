// /{owner}/{repo}/actions/runs/{n}?job=: one run, its jobs and a job's log (HAL-1727).
import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { runPath } from "@/lib/paths";
import { gate } from "@/module/code/loaders.server";
import { getCompare, getRepo } from "@/module/code/data.server";
import { getRun } from "@/module/actions/data.server";
import { RunView } from "@/module/actions/views/RunView";
import { finished } from "@/module/actions/format";
import { isReviewJob } from "@/module/review/format";
import { loadReview } from "@/module/review/data.server";

type Params = { owner: string; repo: string; n: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo, n } = await params;
  return { title: `Run #${decodeURIComponent(n)} · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params, searchParams }: { params: Promise<Params>; searchParams: Promise<{ job?: string; log?: string }> }) {
  const { n } = await params;
  const { job, log } = await searchParams;
  if (!/^\d+$/.test(n)) notFound();
  const { owner, repo } = await gate(params, (o, r) => runPath(o, r, n));
  const [r, run] = await Promise.all([getRepo(owner, repo), getRun(owner, repo, Number(n))]);
  // A finished review job's findings: the server's review of the run's two commits, the same
  // report the job printed (HAL-2270). The summary's Review cell shows them on every job's view,
  // and the job's panel when it is selected.
  const raw = log === "1";
  const reviewJob = run.jobs.find((j) => isReviewJob(j.steps));
  const wantReview = reviewJob && finished(reviewJob.status) && reviewJob.status !== "not_run" && run.base;
  const [review, changes] = await Promise.all([
    wantReview ? loadReview(owner, repo, run.commit, run.base!) : null,
    // What the run was planned from: the files changed since its base. Extra to the page.
    run.base && !raw ? getCompare(owner, repo, run.base, run.commit).catch(() => null) : null,
  ]);
  return <RunView repo={r} run={run} job={job ?? null} now={Date.now()} log={raw} review={review} changes={changes} />;
}
