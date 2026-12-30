// How a run, a job or a step looks everywhere in the dashboard: one glyph per outcome, one square
// per job, grouped by level. A square is ink when the job ran, green when every step came from the
// cache, dashed when the job was left out or never ran, red when it failed, striped while it waits.
import type { Job, Run } from "@/module/actions/format";

export type Kind = "passed" | "cached" | "failed" | "running" | "queued" | "out";

const GLYPH: Record<Kind, React.ReactNode> = {
  passed: (
    <>
      <circle cx="8" cy="8" r="7" fill="#1c1c1c" />
      <path d="m5 8.2 2 2 4-4.4" fill="none" stroke="#fff" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
    </>
  ),
  cached: (
    <>
      <circle cx="8" cy="8" r="6.6" fill="#eaf5ef" stroke="#1f8a5b" strokeWidth="1.2" />
      <path d="m5 8.2 2 2 4-4.4" fill="none" stroke="#1f8a5b" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
    </>
  ),
  failed: (
    <>
      <circle cx="8" cy="8" r="7" fill="#b8432f" />
      <path d="m5.6 5.6 4.8 4.8M10.4 5.6l-4.8 4.8" stroke="#fff" strokeWidth="1.5" strokeLinecap="round" />
    </>
  ),
  running: (
    <>
      <circle cx="8" cy="8" r="6.4" fill="none" stroke="#ecd9ae" strokeWidth="1.6" />
      <path className="spin" d="M8 1.6a6.4 6.4 0 0 1 6.4 6.4" fill="none" stroke="#a66a12" strokeWidth="1.6" strokeLinecap="round" />
    </>
  ),
  queued: (
    <>
      <circle cx="8" cy="8" r="6.4" fill="#fff" stroke="#a66a12" strokeWidth="1.2" />
      <path d="M8 5v3.2l2 1.2" fill="none" stroke="#a66a12" strokeWidth="1.2" strokeLinecap="round" />
    </>
  ),
  out: (
    <>
      <circle cx="8" cy="8" r="6.4" fill="none" stroke="#a6a6a0" strokeWidth="1.2" strokeDasharray="2 2" />
      <path d="M5.5 8h5" stroke="#a6a6a0" strokeWidth="1.2" />
    </>
  ),
};

/** `label` is read out and shown on hover; the glyph alone never carries the state. */
export function St({ kind, label }: { kind: Kind; label?: string }) {
  return (
    <span className="st" title={label ?? kind} role="img" aria-label={label ?? kind}>
      <svg viewBox="0 0 16 16" aria-hidden="true">
        {GLYPH[kind]}
      </svg>
    </span>
  );
}

const KIND: Record<string, Kind> = {
  passed: "passed",
  cached: "cached",
  failed: "failed",
  error: "failed",
  timed_out: "failed",
  running: "running",
  queued: "queued",
  waiting: "queued",
  cancelled: "out",
  not_run: "out",
};

export const kindOf = (status: string | null | undefined): Kind => KIND[status ?? ""] ?? "out";

type Counted = Pick<Run, "status" | "steps" | "steps_cached">;

/** A run whose every step came from the cache is drawn as cached: nothing of it was executed. */
export const runKind = (r: Counted): Kind => (r.status === "passed" && r.steps > 0 && r.steps === r.steps_cached ? "cached" : kindOf(r.status));

const allCached = (j: Job) => j.steps.length > 0 && j.steps.every((s) => s.outcome === "cached");
export const jobKind = (j: Job): Kind => (j.status === "passed" && allCached(j) ? "cached" : kindOf(j.status));

const SQUARE: Record<Kind, string> = { passed: "r", cached: "c", failed: "f", running: "q", queued: "q", out: "o" };

type Stripped = Pick<Run, "jobs_summary" | "left_out">;

/** One square per job, grouped by level; the jobs the trigger left out come last. */
export function Strip({ run }: { run: Stripped }) {
  const levels = new Map<number, Kind[]>();
  for (const j of run.jobs_summary) levels.set(j.level, [...(levels.get(j.level) ?? []), kindOf(j.status)]);
  const groups = [...levels].sort(([a], [b]) => a - b).map(([, kinds]) => kinds);
  if (run.left_out.length) groups.push(run.left_out.map(() => "out" as const));
  if (!groups.length) return null;
  const jobs = run.jobs_summary.length;
  const words = [`${jobs} job${jobs === 1 ? "" : "s"}`, run.left_out.length ? `${run.left_out.length} left out` : ""].filter(Boolean).join(", ");
  return (
    <span className="strip" role="img" aria-label={words} title={words}>
      {groups.map((g, i) => (
        <span key={i} style={{ display: "contents" }}>
          {i ? <b /> : null}
          {g.map((k, n) => (
            <i key={n} className={SQUARE[k]} />
          ))}
        </span>
      ))}
    </span>
  );
}
