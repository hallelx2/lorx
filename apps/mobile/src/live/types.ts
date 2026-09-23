/** What the design's island paints for ci #319 (mobile.js, "Live Activity"), in a form both platforms can draw. */
export type RunActivity = {
  /** "ci #319 is running" | "ci #319 passed" */
  headline: string;
  /** "lorx/lorx · feat/dag" */
  where: string;
  /** "Planner: run jobs as a DAG" */
  commit: string;
  /** "3 of 6 jobs · test (linux)" | "6 jobs passed in 1m 24s" */
  label: string;
  /** 0..100 */
  pct: number;
  /** The compact trailing text: "42%" | "passed" */
  chip: string;
  /** Per job: 2 passed, 1 running, 0 waiting (the island's .jobs row) */
  jobs: number[];
  done: boolean;
  /** Epoch ms the run started. */
  startedAt: number;
};

export type LiveAdapter = {
  /** Ask for whatever the platform needs to show it; resolves false when it cannot. */
  prepare(): Promise<boolean>;
  show(a: RunActivity): void;
  /** The run finished: show the final state, then let it clear itself after `lingerMs`. */
  finish(a: RunActivity, lingerMs: number): void;
  /** Cancelled or dismissed: remove it now. */
  clear(): void;
};
