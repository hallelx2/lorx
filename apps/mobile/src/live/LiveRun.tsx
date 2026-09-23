// Drives the system Live Activity (iOS) / Live Update (Android) from the app's ci #319 run,
// following the design's island (mobile.js): live while running; on pass, a toast and the final
// state for 7 s, then gone; cancelled or dismissed, gone at once.
import { useEffect, useRef } from "react";
import { RUN_JOBS, runSnapshot, useApp } from "@/state/app";
import { useToast } from "@/ui/Toast";
import { adapter } from "./adapter";
import type { RunActivity } from "./types";

const LINGER_MS = 7000;
/** Refresh at most this often; the system draws elapsed time on its own in between. */
const MIN_GAP_MS = 1000;

export function activityFor(progress: number, startedAt: number): RunActivity {
  const s = runSnapshot(progress);
  return {
    headline: s.done ? "ci #319 passed" : "ci #319 is running",
    where: "lorx/lorx · feat/dag",
    commit: "Planner: run jobs as a DAG",
    label: s.label,
    pct: s.pct,
    chip: s.done ? "passed" : `${s.pct}%`,
    jobs: RUN_JOBS.map((_, i) => (s.done || i < s.current ? 2 : i === s.current ? 1 : 0)),
    done: s.done,
    startedAt,
  };
}

export function LiveRun() {
  const { run, progress, markRunDone, dismissRun, cr, setCr } = useApp();
  const toast = useToast();
  const ready = useRef<Promise<boolean> | null>(null);
  const last = useRef({ at: 0, pct: -1, job: -1 });
  const live = !run.dismissed && run.cancelled == null;

  // ask once, the first time there is something to show (runs before the effect below)
  useEffect(() => {
    if (live && !ready.current) ready.current = adapter.prepare().catch(() => false);
  }, [live]);

  useEffect(() => {
    if (!live) {
      adapter.clear();
      last.current = { at: 0, pct: -1, job: -1 };
      return;
    }
    const a = activityFor(progress, run.start);
    if (a.done) {
      if (!run.done) {
        markRunDone();
        // armed auto-merge merges now, on whatever screen you are on; otherwise the design's nudge
        if (cr.autoMerge && !cr.merged) {
          setCr((s) => ({ ...s, merged: true, autoMerge: false }));
          toast("ci #319 passed. Merged #42 into main.", "i-merge");
        } else if (!cr.merged) toast("ci #319 passed on feat/dag. #42 is ready to merge.", "d-okc");
        ready.current?.then((ok) => ok && adapter.finish(a, LINGER_MS));
      }
      return;
    }
    const job = a.jobs.indexOf(1);
    const now = Date.now();
    const l = last.current;
    // a new job is worth showing at once; a percent tick waits for the gap
    if (job !== l.job || (a.pct !== l.pct && now - l.at >= MIN_GAP_MS)) {
      last.current = { at: now, pct: a.pct, job };
      ready.current?.then((ok) => ok && adapter.show(a));
    }
  }, [live, progress, run.start, run.done, markRunDone, toast, cr.autoMerge, cr.merged, setCr]);

  // the design lets the passed island linger 7 s, then dismisses the run
  useEffect(() => {
    if (!run.done || run.dismissed) return;
    const t = setTimeout(dismissRun, LINGER_MS);
    return () => clearTimeout(t);
  }, [run.done, run.dismissed, dismissRun]);

  return null;
}

