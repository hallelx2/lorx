// How runs, jobs and steps read on screen: one status vocabulary for the list, the run page
// and the log, taken from the API's words (api/runs.rs) and drawn with the design's icons.
import type { components } from "@lorx/api";

type S = components["schemas"];
export type Run = S["RunOut"];
export type RunDetail = S["RunDetail"];
export type Job = S["JobOut"];
export type Step = S["StepOut"];
export type LogLine = S["LogLine"];

/** A workflow problem, as the planner records it on a run whose status is `error`. */
export type Problem = { severity?: string; line?: number; column?: number; message?: string; file?: string };

/** The design's four looks: done well, done badly, in motion, and set aside. */
export type Look = "ok" | "bad" | "run" | "skip";

const LOOK: Record<string, Look> = {
  passed: "ok",
  cached: "ok",
  failed: "bad",
  error: "bad",
  timed_out: "bad",
  cancelled: "skip",
  not_run: "skip",
  waiting: "run",
  queued: "run",
  running: "run",
};

export const lookOf = (status: string | null | undefined): Look => LOOK[status ?? ""] ?? "skip";

/** The sprite icon for a look (app sprite ids). */
export const iconOf = (look: Look) => (({ ok: "d-okc", bad: "d-fail", run: "d-run", skip: "d-skip" }) as const)[look];

/** The class the design colours an icon with: `sk` for skipped, else the look itself. */
export const iconClass = (look: Look): string => (look === "skip" ? "sk" : look);

const WORDS: Record<string, string> = {
  passed: "Passed",
  cached: "Cached",
  failed: "Failed",
  error: "Workflow error",
  timed_out: "Timed out",
  cancelled: "Cancelled",
  not_run: "Not run",
  waiting: "Waiting",
  queued: "Queued",
  running: "Running",
};

export const statusWord = (status: string | null | undefined): string => WORDS[status ?? ""] ?? status ?? "Unknown";

/** Whether nothing more will happen to it. */
export const finished = (status: string): boolean => !["queued", "running", "waiting"].includes(status);

export function triggerWord(run: Pick<Run, "trigger" | "branch">): string {
  switch (run.trigger) {
    case "push":
      return run.branch ? `Push to ${run.branch}` : "Push";
    case "manual":
      return run.branch ? `Run by hand on ${run.branch}` : "Run by hand";
    case "schedule":
      return "Schedule";
    case "change_request":
      return "Change request";
    default:
      return run.trigger;
  }
}

/** `31.2s`, `4m 05s`, `1h 12m`. */
export function duration(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return "—";
  if (seconds < 60) return `${seconds < 10 ? seconds.toFixed(1) : Math.round(seconds)}s`;
  const m = Math.floor(seconds / 60);
  if (m < 60) return `${m}m ${String(Math.round(seconds % 60)).padStart(2, "0")}s`;
  return `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, "0")}m`;
}

/** Seconds between two instants, or up to `now` while it is still going; null before it starts. */
export function elapsed(start: string | null | undefined, end: string | null | undefined, now: number): number | null {
  if (!start) return null;
  const a = Date.parse(start);
  const b = end ? Date.parse(end) : now;
  return Number.isFinite(a) && Number.isFinite(b) ? Math.max(0, (b - a) / 1000) : null;
}

/**
 * Seconds a job waited for a runner: from when it was ready (its needs done) to when a runner
 * took it, or up to `now` while it still waits. Null for a job that never queued.
 */
export function waited(job: { queued_at?: string | null; started_at?: string | null }, now: number): number | null {
  return elapsed(job.queued_at, job.started_at, now);
}

/** `now`, `14m ago`, `3h ago`, `2d ago`, then the date. */
export function ago(at: string | null | undefined, now: number): string {
  if (!at) return "";
  const t = Date.parse(at);
  if (!Number.isFinite(t)) return "";
  const s = Math.max(0, (now - t) / 1000);
  if (s < 45) return "now";
  if (s < 3600) return `${Math.round(s / 60)}m ago`;
  if (s < 86400) return `${Math.round(s / 3600)}h ago`;
  if (s < 86400 * 14) return `${Math.round(s / 86400)}d ago`;
  return new Date(t).toISOString().slice(0, 10);
}

export const shortSha = (sha: string) => sha.slice(0, 7);

/** A step's outcome word and how long it took, as the step row shows it. */
export function stepTime(step: Step): string {
  if (step.outcome === "cached") return "cached";
  if (step.outcome === "not_run") return "not run";
  return step.seconds == null ? "" : duration(step.seconds);
}

/** The median of some numbers, or null for none. */
export function median(xs: number[]): number | null {
  if (!xs.length) return null;
  const s = [...xs].sort((a, b) => a - b);
  const mid = Math.floor(s.length / 2);
  return s.length % 2 ? s[mid] : (s[mid - 1] + s[mid]) / 2;
}

/** The event kinds that change what the Actions pages show (HAL-2182). */
export const RUN_KINDS = ["run_created", "run_updated", "job_queued", "job_started", "job_finished"];
