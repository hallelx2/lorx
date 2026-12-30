// The home page's numbers, worked out from the runs the API returned (up to 100 per repository).
// When a repository was cut off at that limit inside the window, a count is a lower bound and
// says so ("214+"), and no week-on-week change is drawn from it.
import { elapsed, median, type Run } from "./format";

const WEEK = 7 * 86400_000;
/** What one request returns at most: exactly this many means older runs exist, unread. */
export const RUNS_READ = 100;

/** Whether one repository's runs were cut off within `window` ms of now. */
export function cutOff(runs: Run[], now: number, window: number, limit = RUNS_READ): boolean {
  if (runs.length < limit) return false;
  return now - Math.min(...runs.map((r) => Date.parse(r.created_at))) < window;
}

export type RunStats = {
  runs: number;
  /** Counts are "at least": older runs of the week were not read. */
  atLeast: boolean;
  /** Change on the week before in whole percent; null when it is not known. */
  change: number | null;
  /** Share of steps that came from the cache, 0 to 100; null when no step ran. */
  cached: number | null;
  /** Median seconds from start to finish of the runs that passed or failed. */
  median: number | null;
  leftOut: number;
};

/** The last 7 days across repositories; each inner list is one repository's latest runs. */
export function weekStats(perRepo: Run[][], now: number): RunStats {
  const all = perRepo.flat();
  const age = (r: Run) => now - Date.parse(r.created_at);
  const week = all.filter((r) => age(r) < WEEK);
  const before = all.filter((r) => age(r) >= WEEK && age(r) < 2 * WEEK).length;
  const steps = week.reduce((n, r) => n + r.steps, 0);
  const times = week
    .filter((r) => r.status === "passed" || r.status === "failed")
    .map((r) => elapsed(r.started_at, r.finished_at, now))
    .filter((x): x is number => x != null);
  const known = before > 0 && !perRepo.some((runs) => cutOff(runs, now, 2 * WEEK));
  return {
    runs: week.length,
    atLeast: perRepo.some((runs) => cutOff(runs, now, WEEK)),
    change: known ? Math.round(((week.length - before) / before) * 100) : null,
    cached: steps ? Math.round((week.reduce((n, r) => n + r.steps_cached, 0) / steps) * 100) : null,
    median: median(times),
    leftOut: week.reduce((n, r) => n + r.left_out.length, 0),
  };
}

/** Runs queued for over two minutes: no runner with the labels their jobs ask for has taken them. */
export const stuckRuns = (runs: Run[], now: number): Run[] => runs.filter((r) => r.status === "queued" && now - Date.parse(r.created_at) > 120_000);
