// TEMPORARY: change requests and issues, copied from design-source/mobile/list.html.
// Replaced by the lorx-server API (HAL-1455); delete this file with the swap.
import type { IconId } from "@/ui/Icon";
import type { Person } from "@/ui/people";

export type CR = { n: number; t: string; who: string; img?: Person; bot?: boolean; st: "open" | "draft" | "merged"; ci: "run" | "ok" | "bad"; rv: Person[]; c: number; diff: string; tags: string[]; stack?: string; iss?: string };
export type Issue = { n: string; t: string; who: string; img?: Person; bot?: boolean; st: IconId; prio: string; p: number; tags: string[]; c: number; cyc: string; lbl: string; done?: boolean };

export const CRS: CR[] = [
  { n: 42, t: "Planner: run jobs as a DAG", who: "tomi", img: "women-21", st: "open", ci: "run", rv: ["women-68", "men-32"], c: 14, diff: "+214 −61", tags: ["review", "mine"], stack: "1 of 2", iss: "LX-123" },
  { n: 48, t: "Honour needs: on matrix jobs", who: "agent 7f3b", bot: true, st: "draft", ci: "ok", rv: ["men-32"], c: 2, diff: "+38 −9", tags: ["review", "mine"], iss: "LX-127" },
  { n: 44, t: "Lease heartbeat jitter", who: "anna", img: "women-68", st: "draft", ci: "bad", rv: [], c: 3, diff: "+57 −12", tags: [], iss: "LX-131" },
  { n: 43, t: "Graph view for workflow runs", who: "anna", img: "women-68", st: "open", ci: "ok", rv: ["men-75"], c: 8, diff: "+402 −20", tags: [], stack: "2 of 2", iss: "LX-123" },
  { n: 45, t: "Cache warm runners by image digest", who: "aliva", img: "women-44", st: "merged", ci: "ok", rv: ["men-32", "men-75"], c: 6, diff: "+120 −44", tags: ["mine"] },
  { n: 41, t: "Stream logs over one websocket per run", who: "abrar", img: "men-75", st: "merged", ci: "ok", rv: ["women-68"], c: 11, diff: "+310 −190", tags: [] },
];

export const ISSUES: Issue[] = [
  { n: "LX-131", t: "Lease renewal drops the heartbeat under load", who: "abrar", img: "men-75", st: "s-prog", prio: "Urgent", p: 0, tags: ["mine"], c: 6, cyc: "Cycle 14", lbl: "runner" },
  { n: "LX-123", t: "Workflow graph view", who: "anna", img: "women-68", st: "s-prog", prio: "High", p: 1, tags: [], c: 12, cyc: "Cycle 14", lbl: "planner" },
  { n: "LX-127", t: "Planner ignores needs: on matrix jobs", who: "agent 7f3b", bot: true, st: "s-rev", prio: "High", p: 1, tags: ["mine"], c: 4, cyc: "Cycle 14", lbl: "bug" },
  { n: "LX-134", t: "Show which runner image a job used", who: "hallelx2", img: "men-32", st: "s-todo", prio: "Medium", p: 2, tags: ["mine"], c: 1, cyc: "Cycle 15", lbl: "runner" },
  { n: "LX-138", t: "bit stack: rebase dependants after a merge", who: "tobi", img: "men-11", st: "s-todo", prio: "Medium", p: 2, tags: [], c: 3, cyc: "Cycle 15", lbl: "bit" },
  { n: "LX-119", t: "Docs: self-hosting with Nix", who: "kemi", img: "women-65", st: "s-back", prio: "Low", p: 3, tags: [], c: 0, cyc: "Backlog", lbl: "docs" },
  { n: "LX-112", t: "Signed pushes by default", who: "tobi", img: "men-11", st: "s-done", prio: "High", p: 1, tags: [], c: 9, cyc: "Cycle 13", lbl: "bit", done: true },
];

/** Issues the design has a detail page for. */
export const ISSUE_PAGES = ["LX-131", "LX-127"];

export const CR_CHIPS: [string, string][] = [["open", "Open"], ["review", "Needs your review"], ["mine", "Yours"], ["draft", "Drafts"], ["merged", "Merged"]];
export const ISSUE_CHIPS: [string, string][] = [["active", "Active"], ["mine", "Assigned to you"], ["urgent", "Urgent"], ["backlog", "Backlog"], ["done", "Done"]];

export const crMatch = (x: CR, f: string) => ({ open: x.st !== "merged", review: x.tags.includes("review"), mine: x.tags.includes("mine"), draft: x.st === "draft", merged: x.st === "merged" })[f] ?? false;
export const issueMatch = (x: Issue, f: string) => ({ active: !x.done && x.st !== "s-back", mine: x.tags.includes("mine"), urgent: x.p === 0, backlog: x.st === "s-back", done: !!x.done })[f] ?? false;
