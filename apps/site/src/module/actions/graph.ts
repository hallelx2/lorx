// Where the run page draws each job: one column per level the planner put it in, columns centred
// on the tallest, then a last column for the jobs the trigger left out. Sizes are the design's.
import type { Job, RunDetail } from "./format";

export const NODE_W = 210;
export const NODE_H = 68;
const COL = 276;
const ROW = 92;
const X0 = 36;
const Y0 = 54;

export type Placed<T> = { item: T; x: number; y: number };
export type Edge = { d: string; x: number; y: number; from: Job; to: Job };
export type Shared = { x: number; y: number; text: string };
export type Graph = { width: number; height: number; columns: { x: number; label: string }[]; jobs: Placed<Job>[]; out: Placed<RunDetail["left_out"][number]>[]; edges: Edge[]; shared: Shared[] };

const r1 = (n: number) => Math.round(n * 10) / 10;

/** An edge from the right of one job to the left of another: straight, or two rounded turns. */
function path(x1: number, y1: number, x2: number, y2: number): string {
  if (y1 === y2) return `M${x1} ${r1(y1)} H${x2}`;
  // The turn sits in the gap before the target, so an edge over a level never crosses a job there.
  const mid = x2 - (COL - NODE_W) / 2;
  const up = y2 < y1 ? -1 : 1;
  return `M${x1} ${r1(y1)} H${mid - 8} Q${mid} ${r1(y1)} ${mid} ${r1(y1 + 8 * up)} V${r1(y2 - 8 * up)} Q${mid} ${r1(y2)} ${mid + 8} ${r1(y2)} H${x2}`;
}

const WORDS = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];
const word = (n: number) => WORDS[n] ?? String(n);

/** Steps several jobs share (the same cache key), said once above the job that carried it. */
export function sharedSteps(jobs: Job[]): { job: Job; text: string }[] {
  const by = new Map<string, { job: Job; outcome?: string | null }[]>();
  for (const job of jobs)
    for (const s of job.steps) {
      const at = s.key ? (by.get(s.key) ?? []) : null;
      if (!at || at.some((x) => x.job === job)) continue;
      at.push({ job, outcome: s.outcome });
      by.set(s.key!, at);
    }
  // Jobs sharing the same set of steps get one line, not one per step.
  const groups = new Map<string, { jobs: Job[]; steps: number; ran: number; carrier: Job }>();
  for (const uses of by.values()) {
    if (uses.length < 2) continue;
    const ran = uses.filter((u) => u.outcome && u.outcome !== "cached" && u.outcome !== "not_run");
    const carrier = (ran[0] ?? uses[0]).job;
    const id = uses.map((u) => u.job.key).join("\n");
    const g = groups.get(id) ?? { jobs: uses.map((u) => u.job), steps: 0, ran: 0, carrier };
    g.steps++;
    g.ran = Math.max(g.ran, ran.length);
    groups.set(id, g);
  }
  const out = new Map<Job, { steps: number; jobs: number; ran: number }>();
  for (const g of groups.values()) {
    const had = out.get(g.carrier);
    if (!had || g.jobs.length > had.jobs) out.set(g.carrier, { steps: g.steps, jobs: g.jobs.length, ran: g.ran });
  }
  return [...out].map(([job, g]) => ({
    job,
    text: `${word(g.steps)} step${g.steps === 1 ? "" : "s"} · ${word(g.jobs)} jobs${g.ran === 1 ? " · ran once" : g.ran === 0 ? " · from cache" : ""}`,
  }));
}

export function layout(run: Pick<RunDetail, "jobs" | "left_out">): Graph {
  const levels = [...new Set(run.jobs.map((j) => j.level))].sort((a, b) => a - b).map((l) => run.jobs.filter((j) => j.level === l));
  const rows = Math.max(1, run.left_out.length, ...levels.map((l) => l.length));
  const top = (n: number) => Y0 + ((rows - n) * ROW) / 2;
  const jobs = levels.flatMap((l, c) => l.map((item, i) => ({ item, x: X0 + c * COL, y: top(l.length) + i * ROW })));
  const outX = X0 + levels.length * COL;
  const out = run.left_out.map((item, i) => ({ item, x: outX, y: top(run.left_out.length) + i * ROW }));
  const edges: Edge[] = [];
  for (const to of jobs)
    for (const need of to.item.needs)
      // `needs` names a job; a matrix job has several instances, and each one is needed.
      for (const from of jobs)
        if (from.item.job === need || from.item.key === need) {
          const y2 = to.y + NODE_H / 2;
          edges.push({ d: path(from.x + NODE_W, from.y + NODE_H / 2, to.x, y2), x: to.x, y: y2, from: from.item, to: to.item });
        }
  const at = new Map(jobs.map((p) => [p.item, p]));
  const shared = sharedSteps(run.jobs).map(({ job, text }) => ({ x: at.get(job)!.x, y: at.get(job)!.y - 25, text }));
  const columns = levels.map((_, c) => ({ x: X0 + c * COL, label: `Level ${c}` }));
  if (out.length) columns.push({ x: outX, label: "Left out" });
  return { width: Math.max(1, columns.length) * COL - 24, height: Y0 + rows * ROW + 8, columns, jobs, out, edges, shared };
}
