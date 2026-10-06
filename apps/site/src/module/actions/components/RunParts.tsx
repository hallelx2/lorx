// The pieces both Actions dashboards draw: a repository's (/{owner}/{repo}/actions) and the
// account's (/actions). One run row, the four numbers, the status tabs and the stuck-queue
// notice, so the two pages cannot drift apart.
import Link from "next/link";
import { commitPath, runPath } from "@/lib/paths";
import type { RunsQuery, StatusFilter } from "../data.server";
import { ago, duration, elapsed, iconClass, iconOf, lookOf, median, shortSha, statusWord, triggerWord, type Run } from "../format";
import { RowMenuActions } from "../client/RunActions";

export const TABS: [StatusFilter | undefined, string][] = [
  [undefined, "All"],
  ["failed", "Failed"],
  ["running", "Running"],
  ["queued", "Queued"],
  ["passed", "Passed"],
];

export const TRIGGER_WORD: Record<NonNullable<RunsQuery["trigger"]>, string> = {
  push: "a push",
  manual: "hand",
  schedule: "the schedule",
  change_request: "a change request",
};

/** Status tabs as links: `hrefFor(status)` builds each tab's URL. */
export function StatusTabs({ current, hrefFor }: { current?: StatusFilter; hrefFor: (s: StatusFilter | undefined) => string }) {
  return (
    <div className="seg2" role="tablist" aria-label="Status">
      {TABS.map(([s, label]) => (
        <Link key={label} role="tab" aria-selected={current === s} href={hrefFor(s)}>
          {label}
        </Link>
      ))}
    </div>
  );
}

const DAY = 86400_000;

/**
 * The last 7 days as rolling 24-hour windows ending now, oldest first, so the bars add up to
 * "Runs this week" (the last 7×24 hours) and need no time zone.
 */
function lastSevenDays(now: number): { start: number; label: string }[] {
  return Array.from({ length: 7 }, (_, i) => {
    const back = 6 - i;
    const start = now - (back + 1) * DAY;
    const label = back === 0 ? "Last 24 hours" : back === 1 ? "1 day ago" : `${back} days ago`;
    return { start, label };
  });
}

/**
 * Runs grouped into those windows. A window that starts before `since` (the source was cut off
 * there) has no data, rather than fewer runs.
 */
function byDay(runs: Run[], now: number, since?: number): { label: string; runs: Run[] | null }[] {
  return lastSevenDays(now).map(({ start, label }) => ({
    label,
    runs:
      since !== undefined && start < since
        ? null
        : runs.filter((r) => {
            const t = Date.parse(r.created_at);
            return t >= start && t < start + DAY;
          }),
  }));
}

type Bar = { label: string; value: number | null; text: string };

/**
 * The design's sparkline: 7 bars, the latest highlighted. A day with no data is an empty slot, a
 * day whose value is 0 a sliver, so "nothing to measure" never reads as "zero". `max` fixes the
 * scale (100 for a percentage); otherwise the tallest bar sets it.
 */
function Spark({ bars, bad, max: fixed }: { bars: Bar[]; bad?: (v: number) => boolean; max?: number }) {
  const max = fixed ?? Math.max(0, ...bars.map((b) => b.value ?? 0));
  return (
    <div className="spark" role="img" aria-label={bars.map((b) => `${b.label}: ${b.text}`).join("; ")}>
      {bars.map((b, i) => {
        const cls = [i === bars.length - 1 ? "hi" : "", b.value != null && bad?.(b.value) ? "bad" : "", b.value == null ? "none" : ""].filter(Boolean).join(" ");
        const height = b.value == null ? "100%" : max > 0 ? `${Math.max(6, Math.round((b.value / max) * 100))}%` : "6%";
        return <i key={b.label} className={cls || undefined} style={{ height }} title={`${b.label}: ${b.text}`} data-value={b.value ?? ""} />;
      })}
    </div>
  );
}

const NOT_READ = "older than the runs read here";

/**
 * The four series the tiles draw, one bar per day. `since`: the runs are complete only from this
 * instant (a source cut off at its limit), so earlier days show no data.
 */
export function dailySeries(runs: Run[], now: number, since?: number) {
  const days = byDay(runs, now, since);
  const took = (r: Run) => elapsed(r.started_at, r.finished_at, now);
  const wait = (r: Run) => elapsed(r.created_at, r.started_at, now);
  const nums = (xs: (number | null)[]) => xs.filter((x): x is number => x != null);
  return {
    runs: days.map(({ label, runs: d }) =>
      d ? { label, value: d.length, text: `${d.length} run${d.length === 1 ? "" : "s"}` } : { label, value: null, text: NOT_READ },
    ),
    median: days.map(({ label, runs: d }) => {
      if (!d) return { label, value: null, text: NOT_READ };
      const m = median(nums(d.filter((r) => ["passed", "failed"].includes(r.status)).map(took)));
      return { label, value: m, text: m == null ? "no finished runs" : duration(m) };
    }),
    start: days.map(({ label, runs: d }) => {
      if (!d) return { label, value: null, text: NOT_READ };
      const m = median(nums(d.filter((r) => r.started_at).map(wait)));
      return { label, value: m, text: m == null ? "no run started" : duration(m) };
    }),
    pass: days.map(({ label, runs: d }) => {
      if (!d) return { label, value: null, text: NOT_READ };
      const done = d.filter((r) => ["passed", "failed"].includes(r.status));
      const v = done.length ? Math.round((done.filter((r) => r.status === "passed").length / done.length) * 100) : null;
      return { label, value: v, text: v == null ? "none finished" : `${v}% of ${done.length}` };
    }),
  };
}

/**
 * Whether one repository's latest runs (as the API returned them, up to 100) were cut off within
 * the last two weeks: then counts over that window are lower bounds.
 */
/**
 * From when one repository's latest runs (up to `limit`) are complete: its oldest run's time
 * when the API returned the limit (older runs exist, unread), else undefined (all were read).
 */
export function completeSince(runs: Run[], limit = 100): number | undefined {
  return runs.length < limit ? undefined : Math.min(...runs.map((r) => Date.parse(r.created_at)));
}

export function cutOffRecently(runs: Run[], now: number, limit = 100): boolean {
  if (runs.length < limit) return false;
  const oldest = Math.min(...runs.map((r) => Date.parse(r.created_at)));
  return now - oldest < 14 * 86400_000;
}

/** Runs queued for over two minutes: no runner with the labels their jobs ask for has taken them. */
export function stuckRuns(runs: Run[], now: number): Run[] {
  return runs.filter((r) => r.status === "queued" && now - Date.parse(r.created_at) > 120_000);
}

export function StuckNotice({ count, children }: { count: number; children: React.ReactNode }) {
  if (!count) return null;
  return (
    <div className="notice warn" role="status">
      <svg>
        <use href="#d-clock" />
      </svg>
      <div>
        <b>{count === 1 ? "1 run is" : `${count} runs are`} waiting for a runner.</b> No runner with the labels these jobs ask for has
        taken them. {children}
      </div>
    </div>
  );
}

export function RunRow({
  run,
  owner,
  repo,
  now,
  canRun,
  branchHref,
  triggerHref,
  showRepo = false,
}: {
  run: Run;
  owner: string;
  repo: string;
  now: number;
  canRun: boolean;
  branchHref: string | null;
  triggerHref: string | null;
  /** On the account's dashboard, each row names its repository. */
  showRepo?: boolean;
}) {
  const look = lookOf(run.status);
  const took = elapsed(run.started_at, run.finished_at, now);
  const text = [showRepo ? `${owner}/${repo}` : null, run.number, run.workflow, run.branch, run.commit, run.actor, run.trigger, run.status]
    .filter(Boolean)
    .join(" ")
    .toLowerCase();
  const menuId = `rm-${owner}-${repo}-${run.number}`.replace(/[^\w-]/g, "_");
  return (
    <div className="rrow" data-run-row="" data-text={text}>
      <svg className={iconClass(look)} aria-label={statusWord(run.status)}>
        <use href={`#${iconOf(look)}`} />
      </svg>
      <div className="t">
        <Link href={runPath(owner, repo, run.number)}>
          {showRepo ? (
            <span className="muted" style={{ fontWeight: 500 }}>
              {owner}/{repo} ·{" "}
            </span>
          ) : null}
          {run.workflow} #{run.number}
          {run.attempt > 1 ? <span className="muted" style={{ fontWeight: 400 }}> · attempt {run.attempt}</span> : null}
        </Link>
        <div className="sub">
          <b>{statusWord(run.status)}</b>
          {triggerHref ? (
            <Link href={triggerHref} title="Only runs started this way">
              {triggerWord(run)}
            </Link>
          ) : (
            <span>{triggerWord(run)}</span>
          )}
          <Link href={commitPath(owner, repo, run.commit)}>
            <code>{shortSha(run.commit)}</code>
          </Link>
          {run.actor ? <span>by {run.actor}</span> : null}
          {run.status === "error" && run.problems.length ? (
            <span>
              {run.problems.length} problem{run.problems.length === 1 ? "" : "s"} in the workflow
            </span>
          ) : null}
        </div>
      </div>
      <div className="br">
        {run.branch ? (
          branchHref ? (
            <Link href={branchHref}>
              <code>{run.branch}</code>
            </Link>
          ) : (
            <code>{run.branch}</code>
          )
        ) : null}
      </div>
      <div className="when">
        <b>{run.status === "queued" ? "queued" : duration(took)}</b>
        {/* The latest attempt's time, beside its duration: a re-run is when it ran again, not
            when the run was first created. */}
        <span title={`Created ${new Date(run.created_at).toUTCString()}`}>{ago(run.finished_at ?? run.started_at ?? run.created_at, now)}</span>
      </div>
      <div className="dd">
        <button className="icon-btn sm" data-dd={menuId} aria-label="Run actions" aria-expanded="false">
          <svg>
            <use href="#d-dots" />
          </svg>
        </button>
        <div className="menu" id={menuId} hidden>
          {canRun ? <RowMenuActions owner={owner} repo={repo} run={run.number} status={run.status} /> : null}
          <Link href={runPath(owner, repo, run.number)}>
            <svg>
              <use href="#d-file" />
            </svg>
            View logs
          </Link>
        </div>
      </div>
    </div>
  );
}

/**
 * The four numbers, read from `recent`, the latest runs. `capped`: the source was cut off inside
 * the last two weeks (a repository returned its limit of 100, the oldest of them that recent), so
 * the week's count is a lower bound and no trend is drawn.
 */
export function Stats({ recent, now, capped, since }: { recent: Run[]; now: number; capped?: boolean; since?: number }) {
  if (capped === undefined) capped = cutOffRecently(recent, now);
  if (since === undefined) since = completeSince(recent);
  const week = recent.filter((r) => now - Date.parse(r.created_at) < 7 * 86400_000);
  const lastWeek = recent.filter((r) => {
    const age = now - Date.parse(r.created_at);
    return age >= 7 * 86400_000 && age < 14 * 86400_000;
  });
  const done = recent.filter((r) => ["passed", "failed"].includes(r.status));
  const times = done.map((r) => elapsed(r.started_at, r.finished_at, now)).filter((x): x is number => x != null);
  const waits = recent
    .filter((r) => r.started_at)
    .map((r) => elapsed(r.created_at, r.started_at, now))
    .filter((x): x is number => x != null);
  const passRate = done.length ? Math.round((done.filter((r) => r.status === "passed").length / done.length) * 100) : null;
  const sorted = [...times].sort((a, b) => a - b);
  const p95 = sorted.length ? sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))] : null;
  const weekCount = capped ? `${week.length}+` : String(week.length);
  let trend: string;
  if (lastWeek.length && !capped) {
    const pct = Math.round(((week.length - lastWeek.length) / lastWeek.length) * 100);
    trend = `${pct >= 0 ? "+" : ""}${pct}% on last week`;
  } else trend = week.length === recent.length ? "all recent runs" : `of the latest ${recent.length}`;

  const series = dailySeries(recent, now, since);

  return (
    <section className="box kpis" data-od-id="actions-stats">
      <div className="kpi">
        <span>Runs this week</span>
        <b>{weekCount}</b>
        <small>{trend}</small>
        <Spark bars={series.runs} />
      </div>
      <div className="kpi">
        <span>Median run</span>
        <b>{duration(median(times))}</b>
        <small>{p95 != null ? `p95 ${duration(p95)}` : "no finished runs yet"}</small>
        <Spark bars={series.median} />
      </div>
      <div className="kpi">
        <span>Median start</span>
        <b>{duration(median(waits))}</b>
        <small>{waits.length ? "from push to a runner" : "no run has started yet"}</small>
        <Spark bars={series.start} />
      </div>
      <div className="kpi">
        <span>Pass rate</span>
        <b>{passRate == null ? "—" : `${passRate}%`}</b>
        <small>{done.length ? `of ${done.length} finished run${done.length === 1 ? "" : "s"}` : "none finished yet"}</small>
        <Spark bars={series.pass} bad={(v) => v < 50} max={100} />
      </div>
    </section>
  );
}
