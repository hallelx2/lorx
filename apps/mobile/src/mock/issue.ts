// TEMPORARY: issues LX-123, LX-131 and LX-127, copied from design-source/mobile/issue.html.
// Replaced by the lorx-server API (HAL-1455); delete this file with the swap.
import type { IconId } from "@/ui/Icon";
import type { Person } from "@/ui/people";

/** Description blocks: a paragraph (inline `code` in backticks) or a bullet list. */
export type Block = ["p", string] | ["ul", string[]];
export type Act = { kind: "ev"; icon: IconId; who: string; what: string; when: string } | { kind: "c"; who: string; img: Person; text: string; when: string };
export type IssueData = { t: string; st: number; pr: number; who: [string, Person | null]; cyc: string; proj: string; lbl: string[]; br: string; d: Block[]; linked: [string, IconId, string, string, "run" | "ok" | "bad"][]; subs: [string, boolean][]; act: Act[] };

export const STATES: [IconId, string][] = [["s-back", "Backlog"], ["s-todo", "Todo"], ["s-prog", "In progress"], ["s-rev", "In review"], ["s-done", "Done"]];
export const PRIORITIES = ["Urgent", "High", "Medium", "Low"];

export const ISSUES: Record<string, IssueData> = {
  "LX-123": {
    t: "Workflow graph view", st: 2, pr: 1, who: ["anna", "women-68"], cyc: "Cycle 14 · ends Fri", proj: "Actions v2", lbl: ["planner", "ui"], br: "anna/lx-123-graph-view",
    d: [["p", "Runs show jobs as a flat list, so it’s hard to see why a job is waiting. Draw the job graph from `needs:`, live, on the run page and on phones."], ["ul", ["Collapse matrix jobs into one node with a count", "Tap a node to jump to its log", "Failed nodes show what they cancelled"]]],
    linked: [["cr.html", "i-cr", "#42 Planner: run jobs as a DAG", "tomi · checks running", "run"], ["cr.html", "i-cr", "#43 Graph view for workflow runs", "anna · stacked on #42", "ok"]],
    subs: [["Planner exposes the graph over the API", true], ["Web: graph on the run page", true], ["Mobile: graph on the run screen", false]],
    act: [{ kind: "ev", icon: "s-prog", who: "anna", what: "moved this to In progress", when: "2 days ago" }, { kind: "c", who: "tomi", img: "women-21", text: "@hallelx2 can the graph collapse matrix jobs into one node? Screens attached.", when: "1 hour ago" }, { kind: "ev", icon: "i-cr", who: "tomi", what: "linked #42", when: "3 hours ago" }],
  },
  "LX-131": {
    t: "Lease renewal drops the heartbeat under load", st: 2, pr: 0, who: ["hallelx2", "men-32"], cyc: "Cycle 14 · due Fri", proj: "Runner reliability", lbl: ["runner", "bug"], br: "hallelx2/lx-131-lease-heartbeat",
    d: [["p", "On ci #318 two runners lost their lease while still working. A 17s GC pause delayed the heartbeat past the 30s ttl."], ["ul", ["Renew at a third of the ttl, not half", "Let the server grant a grace period once", "Add `queue::lease_renews_under_load` to the macOS matrix"]]],
    linked: [["run.html?fail", "d-fail", "ci #318 failed on main", "test (macos) · lease_renews_under_load", "bad"], ["cr.html", "i-cr", "#44 Lease heartbeat jitter", "anna · draft", "bad"]],
    subs: [["Reproduce with a forced GC pause", true], ["Renew at ttl / 3", false]],
    act: [{ kind: "ev", icon: "d-user-plus", who: "abrar", what: "assigned this to you", when: "32 minutes ago" }, { kind: "c", who: "abrar", img: "men-75", text: "Both lost leases were on macOS runners. Might be the older image.", when: "30 minutes ago" }],
  },
  "LX-127": {
    t: "Planner ignores needs: on matrix jobs", st: 3, pr: 1, who: ["agent 7f3b", null], cyc: "Cycle 14", proj: "Actions v2", lbl: ["planner", "bug"], br: "fix/lx-127",
    d: [["p", "A matrix job with `needs:` starts before what it needs has finished, because the planner expands the matrix after resolving needs."]],
    linked: [["cr.html", "i-cr", "#48 Honour needs: on matrix jobs", "agent 7f3b · waiting for your approval", "ok"]],
    subs: [],
    act: [{ kind: "ev", icon: "d-agent", who: "agent 7f3b", what: "started a session from this issue", when: "1 hour ago" }, { kind: "ev", icon: "s-rev", who: "agent 7f3b", what: "moved this to In review", when: "14 minutes ago" }],
  },
};
