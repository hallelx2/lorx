// /{owner}/{repo}/actions/runs/{n}: one run. The numbers, the job graph, and the chosen job
// (`?job=`) with its steps beside what the run changed. `?log=1` is that job's log. While
// anything can still change, the page follows the run's events and re-renders on the server.
import Link from "next/link";
import { LiveRefresh } from "@/components/LiveRefresh";
import { actionsPath, blobPath, commitPath, crPath, profilePath, runPath, workflowsPath } from "@/lib/paths";
import { AppPage, PageHead } from "@/module/app/components/AppPage";
import { Ico } from "@/module/app/components/Ico";
import { jobKind, kindOf, runKind, St } from "@/module/app/components/State";
import type { Comparison, Repo } from "@/module/code/data.server";
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import { ReviewPanel } from "@/module/review/components/ReviewPanel";
import { SevIcons } from "@/module/review/components/SevIcons";
import type { ReviewResult } from "@/module/review/data.server";
import { isReviewJob } from "@/module/review/format";
import reviewCss from "@/module/review/styles";
import { ExternalChecks, LinearIssues } from "@/module/code/components/ExternalChecks";
import { JobLog } from "../client/JobLog";
import { RunControls } from "../client/RunActions";
import { JobGraph, jobTime } from "../components/JobGraph";
import { clock, runTitle, Src } from "../components/RunsTable";
import { ago, duration, elapsed, finished, RUN_KINDS, shortSha, statusWord, stepTime, waited, type Job, type Problem, type RunDetail } from "../format";

export type RunViewProps = {
  repo: Repo;
  run: RunDetail;
  job: string | null;
  now: number;
  /** The job's log asked for (`?log=1`) instead of the run. */
  log?: boolean;
  /** The review of the run's two commits, when the run has a finished review job. */
  review?: ReviewResult | null;
  /** What the run's commits changed against its base, when it has one. */
  changes?: Comparison | null;
};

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

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

function startedBy(run: RunDetail): string {
  const who = run.actor;
  const word = { push: "pushed", change_request: "change request updated", github: "from GitHub", mcp: "started by an agent", manual: "started by hand", schedule: "on schedule" }[run.source.kind] ?? run.source.kind;
  return who ? `${word} ${run.source.kind === "mcp" ? "for" : "by"} ${who}` : word;
}

export function RunView({ repo, run, job: asked, now, log = false, review = null, changes = null }: RunViewProps) {
  const owner = repo.owner.username;
  const name = repo.name;
  const canRun = repo.viewer.can.includes("push");
  const job = pickJob(run.jobs, asked);
  const live = !finished(run.status) || run.jobs.some((j) => !finished(j.status));
  const refresh = <LiveRefresh topics={[`run:${owner}/${name}#${run.number}`]} kinds={RUN_KINDS} active={live} fallbackEvery={30_000} />;
  if (log && job)
    return (
      <AppPage page="run">
        <LogView repo={repo} run={run} job={job} now={now} />
        {refresh}
      </AppPage>
    );

  const kinds = run.jobs.map(jobKind);
  const count = (k: string) => kinds.filter((x) => x === k).length;
  const counts = [
    [count("passed"), "ran"],
    [count("cached"), "cached"],
    [count("failed"), "failed"],
    [count("running"), "running"],
    [count("queued"), "waiting"],
    [count("out"), "not run"],
    [run.left_out.length, "left out"],
  ].filter(([n]) => n);
  const runners = [...new Set(run.jobs.map((j) => j.ran_on ?? j.runner).filter((r): r is string => !!r))];
  const took = elapsed(run.started_at, run.finished_at, now);
  // From when this attempt's jobs were queued: a re-run's wait is not the hours since the run
  // was first created.
  const queued = run.jobs.map((j) => j.queued_at).filter((q): q is string => !!q).sort()[0] ?? run.created_at;
  const problems = (run.problems as Problem[]) ?? [];
  const file = `.lorx/actions/${run.workflow}.yml`;
  const reviewJob = run.jobs.find((j) => isReviewJob(j.steps));
  const hasFailed = run.jobs.some((j) => ["failed", "cancelled", "not_run"].includes(j.status));
  const levels = new Set(run.jobs.map((j) => j.level)).size;
  const kind = runKind(run);

  return (
    <AppPage page="run" css={reviewCss}>
      <SevIcons />
      <PageHead
        eyebrow={
          <>
            Run · <Link href={workflowsPath(owner, name)}>{file}</Link>
          </>
        }
        title={
          <>
            {run.workflow} #{run.number}{" "}
            <span className={`pill ${{ passed: "ran", cached: "cached", failed: "fail", running: "run", queued: "run", out: "out" }[kind]}`} style={{ verticalAlign: "middle", marginLeft: 6 }}>
              <St kind={kind} label={statusWord(run.status)} /> {statusWord(run.status)}
            </span>
          </>
        }
        sub={
          <>
            {runTitle(run)}
            {run.branch ? (
              <>
                {" · "}
                <Link className="mono" href={`${actionsPath(owner, name)}?branch=${encodeURIComponent(run.branch)}`}>
                  {run.branch}
                </Link>
              </>
            ) : null}
            {" · "}
            <Link className="mono" href={commitPath(owner, name, run.commit)}>
              {shortSha(run.commit)}
            </Link>
            {run.source.change_request ? (
              <>
                {" · "}
                <Link href={crPath(owner, name, run.source.change_request)}>CR #{run.source.change_request}</Link>
              </>
            ) : null}
            {` · ${startedBy(run)} · `}
            <time dateTime={run.created_at} title={new Date(run.created_at).toUTCString()}>
              {ago(run.created_at, now)}
            </time>
            {run.attempt > 1 ? ` · attempt ${run.attempt}` : ""}
          </>
        }
        acts={
          <>
            <button type="button" className="btn ghost sm" data-copy="bit run --list" data-copy-msg="Command copied. It prints this plan on your machine.">
              <Ico n="term" />
              bit run --list
            </button>
            {canRun ? <RunControls owner={owner} repo={name} run={run.number} status={run.status} hasFailed={hasFailed} /> : null}
          </>
        }
      />

      <LinearIssues issues={run.linear_issues} />
      <ExternalChecks checks={run.checks} />

      <div className={`sumrow ${reviewJob ? "n5" : "n4"}`} data-od-id="run-summary">
        <div>
          <p className="k">Wall time</p>
          <p className="v">
            {run.started_at ? clock(took) : "—"}
            <small>{run.started_at ? `after ${duration(elapsed(queued, run.started_at, now))} in the queue` : `queued ${ago(queued, now)}`}</small>
          </p>
        </div>
        <div>
          <p className="k">Jobs</p>
          <p className="v">
            {run.jobs.length + run.left_out.length} <small>{counts.map(([n, w]) => `${n} ${w}`).join(" · ")}</small>
          </p>
        </div>
        <div>
          <p className="k">Steps</p>
          <p className="v">
            {run.steps} <small>{run.steps_cached} from cache</small>
          </p>
        </div>
        <div>
          <p className="k">{runners.length > 1 ? "Runners" : "Runner"}</p>
          <p className="v" style={{ fontSize: 16, marginTop: 9 }} title={runners.join(", ")}>
            {runners.length ? <span className="ell">{runners[0]}</span> : <span className="faint">{live ? "waiting" : "none"}</span>}
            {runners.length > 1 ? <small>and {runners.length - 1} more</small> : null}
          </p>
        </div>
        {reviewJob ? (
          <div>
            <p className="k">Review</p>
            <p className="v" style={{ fontSize: 16, marginTop: 9 }}>
              <Link href={runPath(owner, name, run.number, reviewJob.key)} scroll={false}>
                {reviewWord(reviewJob, run.base, review)}
              </Link>
            </p>
          </div>
        ) : null}
      </div>

      {problems.length ? (
        <section className="panel" style={{ marginBottom: 18 }} data-od-id="run-problems">
          <div className="panel-h">
            <h2>Problems in the workflow</h2>
            <div className="r mono">{file}</div>
          </div>
          {problems.map((p, i) => (
            <div className="need" key={i}>
              <St kind={p.severity === "warning" ? "queued" : "failed"} label={p.severity ?? "error"} />
              <div>
                <p className="ti">{p.message ?? JSON.stringify(p)}</p>
                {p.line ? (
                  <p className="me">
                    {p.file ?? file}:{p.line}
                    {p.column ? `:${p.column}` : ""}
                  </p>
                ) : null}
              </div>
            </div>
          ))}
        </section>
      ) : null}

      {run.jobs.length || run.left_out.length ? (
        <section className="panel raised" style={{ marginBottom: 18 }} data-od-id="job-graph">
          <div className="panel-h">
            <h2>Job graph</h2>
            <span className="mono faint" style={{ fontSize: 11.5 }}>
              planned into {plural(levels, "level")}
            </span>
            <div className="r legend">
              <span>
                <i />
                ran
              </span>
              <span>
                <i className="c" />
                cached
              </span>
              <span>
                <i className="o" />
                left out
              </span>
              <span>
                <i className="s" />
                shared step
              </span>
            </div>
          </div>
          <JobGraph owner={owner} repo={name} run={run} selected={job?.key} now={now} />
        </section>
      ) : !problems.length ? (
        <div className="panel none">
          <b>No jobs</b>
          No job in <code>{file}</code> matched this {run.trigger === "push" ? "push: its branches or paths filter it out" : "run"}.
        </div>
      ) : null}

      {job ? (
        <div className={changes || run.left_out.length ? "cols" : undefined}>
          <div className="stack">
            <JobPanel owner={owner} repo={name} run={run} job={job} now={now} />
            {isReviewJob(job.steps) && finished(job.status) && job.status !== "not_run" ? (
              <ReviewPanel owner={owner} repo={name} run={run.number} job={job.key} status={job.status} base={run.base} result={review} />
            ) : null}
          </div>
          {changes || run.left_out.length ? <Changed repo={repo} run={run} changes={changes} /> : null}
        </div>
      ) : null}

      {canRun ? <StepUpDialog /> : null}
      {refresh}
    </AppPage>
  );
}

const shortKey = (key: string) => {
  const k = key.replace(/^.*:/, "");
  return k.length > 9 ? `${k.slice(0, 4)}…${k.slice(-2)}` : k;
};

function JobPanel({ owner, repo, run, job, now }: { owner: string; repo: string; run: RunDetail; job: Job; now: number }) {
  const wait = job.started_at ? waited(job, now) : null;
  return (
    <section className="panel" data-od-id="job">
      <div className="panel-h">
        <St kind={jobKind(job)} label={statusWord(job.status)} />
        <h2>{job.key}</h2>
        <span className="mono faint" style={{ fontSize: 11.5 }}>
          {[plural(job.steps.length, "step"), jobTime(job, now), wait != null && wait >= 2 ? `waited ${duration(wait)} for a runner` : null, job.ran_on ?? job.runner].filter(Boolean).join(" · ")}
        </span>
        <div className="r">
          <Link className="btn ghost sm" href={`${runPath(owner, repo, run.number, job.key)}&log=1`}>
            Logs
          </Link>
        </div>
      </div>
      {job.error ? (
        <p className="note bad" style={{ margin: 14 }} data-od-id="job-error">
          <Ico n="warn" />
          <span>{job.error}</span>
        </p>
      ) : null}
      <ul className="steps">
        {job.steps.map((s, i) => {
          const kind = s.outcome ? kindOf(s.outcome === "timed" ? "timed_out" : s.outcome) : job.status === "running" ? "queued" : "out";
          return (
            <li key={i} className={kind === "cached" ? "cached" : undefined}>
              <St kind={kind} label={s.outcome ? statusWord(s.outcome) : job.status === "running" ? "Not finished yet" : "Not run"} />
              <span title={s.run}>{s.name}</span>
              <span className="c" title={s.key ?? undefined}>
                {s.key && kind === "cached" ? `key ${shortKey(s.key)}` : ""}
              </span>
              <span className="t">{stepTime(s)}</span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** At most this many files are listed; the commit has the rest. */
const FILES = 8;

function Changed({ repo, run, changes }: { repo: Repo; run: RunDetail; changes: Comparison | null }) {
  const files = changes?.files ?? [];
  const owner = repo.owner.username;
  return (
    <section className="panel" data-od-id="what-changed">
      <div className="panel-h">
        <h2>What changed</h2>
        {changes ? (
          <div className="r mono" style={{ fontSize: 11.5 }}>
            {`${plural(files.length, "file")}${changes.files_truncated ? " or more" : ""}`}
          </div>
        ) : null}
      </div>
      <div className="why">
        {files.slice(0, FILES).map((f) => (
          <div className="f" key={f.path}>
            <Ico n="file" />
            <Link className="ell" href={f.status === "deleted" ? commitPath(owner, repo.name, run.commit) : blobPath(owner, repo.name, run.commit, f.path)} title={f.path}>
              {f.path}
            </Link>
            <span className="d">+{f.additions}</span>
            <span className="d m">−{f.deletions}</span>
          </div>
        ))}
        {files.length > FILES ? (
          <p className="faint" style={{ fontSize: 12.5, paddingTop: 8 }}>
            and <Link href={commitPath(owner, repo.name, run.commit)}>{files.length - FILES} more</Link>
          </p>
        ) : null}
        {run.jobs.length || run.left_out.length ? (
          <>
            <p className="arrow">so these ran</p>
            <div className="jobs">
              {run.jobs.map((j) => {
                const k = jobKind(j);
                return (
                  <span className={`pill ${{ passed: "ran", cached: "cached", failed: "fail", running: "run", queued: "run", out: "out" }[k]}`} key={j.id}>
                    {j.key}
                    {k === "cached" ? " · cached" : ""}
                  </span>
                );
              })}
              {run.left_out.map((j) => (
                <span className="pill out" key={j.job} title={j.reason}>
                  {j.job} · left out
                </span>
              ))}
            </div>
          </>
        ) : null}
      </div>
    </section>
  );
}

function LogView({ repo, run, job, now }: { repo: Repo; run: RunDetail; job: Job; now: number }) {
  const owner = repo.owner.username;
  const cached = job.steps.filter((s) => s.outcome === "cached").length;
  const sub = [plural(job.steps.length, "step"), jobTime(job, now), job.ran_on ?? job.runner, cached ? `${plural(cached, "step")} from cache` : null].filter(Boolean).join(" · ");
  return (
    <JobLog
      owner={owner}
      repo={repo.name}
      run={run.number}
      runAttempt={run.attempt}
      job={job}
      head={
        <div>
          <p className="eyebrow">
            <Link href={runPath(owner, repo.name, run.number, job.key)}>
              {run.workflow} #{run.number}
            </Link>{" "}
            · job
          </p>
          <h1>{job.key}</h1>
          <p className="sub">{sub}</p>
        </div>
      }
      nav={
        <nav className="panel ljobs" aria-label="Jobs">
          <p className="eyebrow" style={{ padding: "12px 14px 6px" }}>
            Jobs
          </p>
          {run.jobs.map((j) => (
            <Link key={j.id} className={j.key === job.key ? "lj on" : "lj"} href={`${runPath(owner, repo.name, run.number, j.key)}&log=1`} aria-current={j.key === job.key ? "page" : undefined}>
              <St kind={jobKind(j)} label={statusWord(j.status)} />
              <span className="ell">{j.key}</span>
              <span>{jobTime(j, now)}</span>
            </Link>
          ))}
        </nav>
      }
    />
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
  return `${plural(n, "finding")} · ${review.report.findings.filter((f) => f.severity === top).length} ${top}`;
}
