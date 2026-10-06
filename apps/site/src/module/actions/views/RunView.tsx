// /{owner}/{repo}/actions/runs/{n}: one run, as the design's run screen draws it, from the API.
// The job graph is the planner's levels; a job is chosen by `?job=` so the page, its log and its
// URL agree. While anything is queued or running, the page re-renders every few seconds and the
// log follows its job.
import Link from "next/link";
import { actionsPath, commitPath, runPath, workflowsPath } from "@/lib/paths";
import { CodePage } from "@/module/code/components/CodePage";
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import type { Repo } from "@/module/code/data.server";
import {
  ago,
  duration,
  elapsed,
  waited,
  finished,
  iconClass,
  iconOf,
  lookOf,
  shortSha,
  statusWord,
  triggerWord,
  type Job,
  type Problem,
  type RunDetail,
  RUN_KINDS,
} from "../format";
import css from "../styles";
import { LiveRefresh } from "@/components/LiveRefresh";
import { GraphWires } from "../client/Live";
import { JobLog } from "../client/JobLog";
import { RunControls } from "../client/RunActions";
import { ReviewPanel } from "@/module/review/components/ReviewPanel";
import { SevIcons } from "@/module/review/components/SevIcons";
import { isReviewJob } from "@/module/review/format";
import type { ReviewResult } from "@/module/review/data.server";
import reviewCss from "@/module/review/styles";

export type RunViewProps = {
  repo: Repo;
  run: RunDetail;
  job: string | null;
  now: number;
  /** The raw log asked for (`?log=1`), even for a review job. */
  log?: boolean;
  /** The review of the run's two commits, loaded when the selected job is a finished review. */
  review?: ReviewResult | null;
};

/** Whether the selected job shows as findings: a finished review job, its log not asked for. */
export function showsFindings(job: Job | undefined, log: boolean): job is Job {
  return !!job && !log && isReviewJob(job.steps) && finished(job.status) && job.status !== "not_run";
}

/**
 * The job to show: the one asked for, else the first failed one, else the first cancelled,
 * running or queued one, else the first. A failed job comes before a cancelled one even when it
 * is planned later, because when a run fails fast its other jobs are cancelled, and the job that
 * failed is the one worth reading (HAL-2145).
 */
export function pickJob(jobs: Job[], asked: string | null): Job | undefined {
  return (
    jobs.find((j) => j.key === asked) ??
    jobs.find((j) => j.status === "failed") ??
    jobs.find((j) => j.status === "cancelled") ??
    jobs.find((j) => j.status === "running") ??
    jobs.find((j) => j.status === "queued") ??
    jobs[0]
  );
}

export function RunView({ repo, run, job: asked, now, log = false, review = null }: RunViewProps) {
  const owner = repo.owner.username;
  const name = repo.name;
  const canRun = repo.viewer.can.includes("push");
  const look = lookOf(run.status);
  const selected = pickJob(run.jobs, asked);
  const levels = groupLevels(run.jobs);
  const took = elapsed(run.started_at, run.finished_at, now);
  // From when this attempt's jobs were queued: a re-run's wait is not the hours since the run
  // was first created.
  const queued = run.jobs.map((j) => j.queued_at).filter((q): q is string => !!q).sort()[0] ?? run.created_at;
  const wait = elapsed(queued, run.started_at, now);
  const reviewJob = run.jobs.find((j) => isReviewJob(j.steps));
  const cached = run.jobs.filter((j) => j.status === "cached").length;
  const hasFailed = run.jobs.some((j) => ["failed", "cancelled", "not_run"].includes(j.status));
  const problems = (run.problems as Problem[]) ?? [];
  const annotations = run.jobs.filter((j) => j.error);
  const file = `.lorx/actions/${run.workflow}.yml`;

  return (
    <CodePage repo={repo} tab="actions" extraCss={css + reviewCss}>
      <SevIcons />
      <Link href={actionsPath(owner, name)} className="back">
        <svg>
          <use href="#i-right" />
        </svg>
        All runs
      </Link>
      <div className="rtitle" data-od-id="run-header">
        <svg className={iconClass(look)} aria-label={statusWord(run.status)}>
          <use href={`#${iconOf(look)}`} />
        </svg>
        <h1>
          {run.workflow} <span>#{run.number}</span>
          {run.attempt > 1 ? <span> · attempt {run.attempt}</span> : null}
        </h1>
        {canRun ? <RunControls owner={owner} repo={name} run={run.number} status={run.status} hasFailed={hasFailed} /> : null}
      </div>

      <section className={`box summary${reviewJob ? " six" : ""}`} data-od-id="run-summary">
        <div>
          Status
          <b className={look === "ok" ? "ok" : look === "bad" ? "bad" : undefined}>{statusWord(run.status)}</b>
        </div>
        <div>
          Trigger
          <b>
            {triggerWord(run)}
            {run.actor ? <span className="muted" style={{ fontWeight: 400 }}> · {run.actor}</span> : null}
          </b>
        </div>
        <div>
          Commit
          <b>
            <Link href={commitPath(owner, name, run.commit)}>
              <code style={{ fontSize: "13.5px" }}>{shortSha(run.commit)}</code>
            </Link>{" "}
            {run.branch ? (
              <span className="muted" style={{ fontWeight: 400 }}>
                {run.branch}
              </span>
            ) : null}
          </b>
        </div>
        <div>
          Duration
          <b>{run.started_at ? duration(took) : "—"}</b>
        </div>
        <div>
          {run.started_at ? "Started in" : "Queued"}
          <b>
            {run.started_at ? duration(wait) : ago(queued, now)}
            {cached ? <span className="muted" style={{ fontWeight: 400 }}> · {cached} cached</span> : null}
          </b>
        </div>
        {reviewJob ? (
          <div>
            Review
            <b>
              <Link href={runPath(owner, name, run.number, reviewJob.key)} scroll={false} style={{ textDecoration: "underline", textUnderlineOffset: "3px" }}>
                {reviewWord(reviewJob, run.base, review)}
              </Link>
            </b>
          </div>
        ) : null}
      </section>

      {problems.length ? (
        <section className="box problems" data-od-id="run-problems">
          <div className="box-h">
            Problems in <code style={{ marginLeft: 6 }}>{file}</code>
            <span className="count">{problems.length}</span>
          </div>
          {problems.map((p, i) => (
            <div key={i} className={`prow${p.severity === "warning" ? " warn" : ""}`}>
              <svg>
                <use href={p.severity === "warning" ? "#d-clock" : "#d-fail"} />
              </svg>
              <div>
                {p.message ?? JSON.stringify(p)}
                {p.line ? (
                  <>
                    {" "}
                    <code>
                      {p.file ?? file}:{p.line}
                      {p.column ? `:${p.column}` : ""}
                    </code>
                  </>
                ) : null}
              </div>
            </div>
          ))}
        </section>
      ) : null}

      {run.jobs.length ? (
        <div className="run-grid">
          <section className="box" data-od-id="job-graph">
            <div className="box-h">
              Jobs
              <span className="count">{run.jobs.length}</span>
              <span className="more" style={{ fontWeight: 500 }}>
                From{" "}
                <Link href={workflowsPath(owner, name)} style={{ textDecoration: "underline", textUnderlineOffset: "3px" }}>
                  {file}
                </Link>
                , planned into {levels.length} level{levels.length === 1 ? "" : "s"}
              </span>
            </div>
            <div className="graph">
              <div className="graph-in">
                {levels.map((lvl, i) => (
                  <div className="gcol" key={i}>
                    <h4>Level {i + 1}</h4>
                    {lvl.map((j) => (
                      <JobButton key={j.id} job={j} href={runPath(owner, name, run.number, j.key)} current={selected?.key === j.key} now={now} jobs={run.jobs} />
                    ))}
                  </div>
                ))}
                <GraphWires selected={selected?.key} />
              </div>
            </div>
          </section>

          {showsFindings(selected, log) ? (
            <ReviewPanel owner={owner} repo={name} run={run.number} job={selected.key} status={selected.status} base={run.base} result={review} />
          ) : selected ? (
            <JobLog owner={owner} repo={name} run={run.number} runAttempt={run.attempt} job={selected} />
          ) : null}

          <section className="box" data-od-id="annotations">
            <div className="box-h">
              Annotations
              <span className="count">{annotations.length}</span>
            </div>
            <div className="rows">
              {annotations.length ? (
                annotations.map((j) => (
                  <div className="ann" key={j.id}>
                    <svg style={{ color: j.status === "not_run" ? "var(--muted)" : "var(--bad)" }}>
                      <use href={j.status === "not_run" ? "#d-skip" : "#d-fail"} />
                    </svg>
                    <div>
                      <b>
                        {j.job}: {statusWord(j.status).toLowerCase()}
                      </b>
                      <small>{j.error}</small>
                    </div>
                  </div>
                ))
              ) : (
                <div className="empty" style={{ padding: "24px" }}>
                  {finished(run.status) ? "Nothing to note: no job reported an error." : "Errors from jobs show here as they happen."}
                </div>
              )}
            </div>
          </section>
        </div>
      ) : !problems.length ? (
        <div className="empty box" style={{ padding: "28px" }}>
          <b>No jobs</b>
          No job in {file} matched this {run.trigger === "push" ? "push (its branches or paths)" : "run"}.
        </div>
      ) : null}

      {canRun ? <StepUpDialog /> : null}
      <LiveRefresh
        topics={[`run:${owner}/${name}#${run.number}`]}
        kinds={RUN_KINDS}
        active={!finished(run.status) || run.jobs.some((j) => !finished(j.status))}
        fallbackEvery={30_000}
      />
    </CodePage>
  );
}

/** The Review cell: what the review job found, or why it has nothing to show yet. */
function reviewWord(job: Job, base: string | null | undefined, review: ReviewResult | null): string {
  if (!finished(job.status)) return statusWord(job.status);
  if (job.status === "not_run") return "Not run";
  if (!base) return "Nothing to review";
  if (!review?.report) return statusWord(job.status);
  const n = review.report.findings.length;
  if (!n) return "No findings";
  const top = review.report.findings[0].severity;
  return `${n} finding${n === 1 ? "" : "s"} · ${review.report.findings.filter((f) => f.severity === top).length} ${top}`;
}

function JobButton({ job, href, current, now, jobs }: { job: Job; href: string; current: boolean; now: number; jobs: Job[] }) {
  const look = lookOf(job.status);
  // `needs` names jobs; the graph links instances by key, so map each need to its instances.
  const needs = job.needs.flatMap((n) => jobs.filter((j) => j.job === n || j.key === n).map((j) => j.key));
  const wait = waited(job, now);
  const time =
    job.status === "cached"
      ? "cached"
      : job.started_at
        ? duration(elapsed(job.started_at, job.finished_at, now))
        : job.status === "queued" && wait != null
          ? `queued ${duration(wait)}`
          : statusWord(job.status).toLowerCase();
  const title = job.started_at && wait != null && wait >= 2 ? `Waited ${duration(wait)} for a runner` : undefined;
  return (
    <Link className="job" href={href} scroll={false} aria-current={current ? "true" : undefined} data-job={job.key} data-needs={needs.join(" ")} title={title}>
      <svg className={look === "skip" ? "" : look}>
        <use href={`#${iconOf(look)}`} />
      </svg>
      <span>{job.key}</span>
      <span className="tm">{time}</span>
    </Link>
  );
}

function groupLevels(jobs: Job[]): Job[][] {
  const by = new Map<number, Job[]>();
  for (const j of jobs) by.set(j.level, [...(by.get(j.level) ?? []), j]);
  return [...by.entries()].sort(([a], [b]) => a - b).map(([, js]) => js);
}
