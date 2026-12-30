// The run as a graph: the planner's levels left to right, a line from each job to what waits for
// it, and the jobs the trigger left out. On a phone the same jobs are a list by level.
import Link from "next/link";
import { runPath } from "@/lib/paths";
import { jobKind, St, type Kind } from "@/module/app/components/State";
import { duration, elapsed, statusWord, waited, type Job, type RunDetail } from "../format";
import { layout } from "../graph";

const CLASS: Record<Kind, string> = { passed: "ran", cached: "cached", failed: "failed", running: "running", queued: "wait", out: "out" };

/** A job's time as its node shows it, or the word for its state. */
export function jobTime(job: Job, now: number): string {
  const kind = jobKind(job);
  if (kind === "cached") return "cached";
  if (job.started_at) return duration(elapsed(job.started_at, job.finished_at, now));
  const wait = waited(job, now);
  return job.status === "queued" && wait != null ? `queued ${duration(wait)}` : statusWord(job.status).toLowerCase();
}

/** What a job does, in one line: its only command, or its first step and how many there are. */
function what(job: Job): string {
  const first = job.steps[0];
  if (!first) return "no steps";
  const line = (first.run.trim().split("\n")[0] || first.name).trim();
  return job.steps.length === 1 ? line : `${line} · ${job.steps.length} steps`;
}

const label = (job: Job, now: number) => `${job.key}: ${statusWord(job.status)}, ${jobTime(job, now)}`;

export function JobGraph({ owner, repo, run, selected, now }: { owner: string; repo: string; run: RunDetail; selected?: string; now: number }) {
  const g = layout(run);
  const shared = new Set(g.shared.map((s) => `${s.x},${s.y + 25}`));
  const href = (j: Job) => runPath(owner, repo, run.number, j.key);
  return (
    <>
      <div className="graph grid-bg" style={{ height: g.height }}>
        <div className="gin" style={{ width: g.width }}>
          {g.columns.map((c) => (
            <span className="glevel" style={{ left: c.x }} key={c.x}>
              {c.label}
            </span>
          ))}
          <svg className="edges" aria-hidden="true">
            {g.edges.map((e, i) => {
              const cls = jobKind(e.to) === "out" ? "d" : e.from.key === selected || e.to.key === selected ? "g" : undefined;
              return (
                <g key={i}>
                  <path className={cls} d={e.d} />
                  <circle className={cls} cx={e.x} cy={e.y} r="2.6" />
                </g>
              );
            })}
          </svg>
          {g.jobs.map(({ item: j, x, y }) => {
            const cls = ["gn", CLASS[jobKind(j)], shared.has(`${x},${y}`) ? "shared" : "", j.key === selected ? "sel" : ""].filter(Boolean).join(" ");
            return (
              <Link key={j.id} className={cls} style={{ left: x, top: y }} href={href(j)} scroll={false} aria-label={label(j, now)} aria-current={j.key === selected ? "true" : undefined} data-job={j.key}>
                <span className="gn-h">
                  <St kind={jobKind(j)} label={statusWord(j.status)} />
                  <span className="nm">{j.key}</span>
                  <span className="t">{jobTime(j, now)}</span>
                </span>
                <span className="gn-s">{what(j)}</span>
              </Link>
            );
          })}
          {g.out.map(({ item: j, x, y }) => (
            <div key={j.job} className="gn out" style={{ left: x, top: y }} title={j.reason}>
              <span className="gn-h">
                <St kind="out" label="Left out" />
                <span className="nm">{j.job}</span>
                <span className="t">left out</span>
              </span>
              <span className="gn-s">{j.reason}</span>
            </div>
          ))}
          {g.shared.map((s) => (
            <span className="gtag" style={{ left: s.x, top: s.y - 3 }} key={`${s.x},${s.y}`}>
              {s.text}
            </span>
          ))}
        </div>
      </div>
      <div className="mgraph">
        {g.columns.map((c) => (
          <div key={c.x}>
            <p className="mlv">{c.label}</p>
            {g.jobs
              .filter((p) => p.x === c.x)
              .map(({ item: j, x, y }) => (
                <Link key={j.id} className={["mn", CLASS[jobKind(j)], shared.has(`${x},${y}`) ? "shared" : "", j.key === selected ? "sel" : ""].filter(Boolean).join(" ")} href={href(j)} scroll={false}>
                  <St kind={jobKind(j)} label={statusWord(j.status)} />
                  <span className="grow">
                    <b className="ell">{j.key}</b>
                    <small className="ell">{what(j)}</small>
                  </span>
                  <span className="nowrap">{jobTime(j, now)}</span>
                </Link>
              ))}
            {g.out
              .filter((p) => p.x === c.x)
              .map(({ item: j }) => (
                <div key={j.job} className="mn out">
                  <St kind="out" label="Left out" />
                  <span className="grow">
                    <b className="ell">{j.job}</b>
                    <small>{j.reason}</small>
                  </span>
                  <span className="nowrap">left out</span>
                </div>
              ))}
          </div>
        ))}
      </div>
    </>
  );
}
