// TEMPORARY: the home screen's data, copied from design-source/mobile/home.html.
// Replaced by the lorx-server API (HAL-1455); delete this file with the swap.
import type { IconId } from "@/ui/Icon";
import type { Person } from "@/ui/people";

export type Need = { href: string; icon: IconId; ctx: string; tag: { text: string; high?: boolean; live?: boolean }; title: string; why: [string, boolean?][]; people?: Person[]; foot: string; footMuted?: boolean; action: string; dark?: boolean };

export const NEEDS: Need[] = [
  { href: "cr.html", dark: true, icon: "i-cr", ctx: "lorx/lorx #42", tag: { text: "review", high: true }, title: "Planner: run jobs as a DAG", why: [["anna", true], [" asked for your review. The review engine found "], ["1 high", true], [" finding in "], ["planner.rs"]], people: ["women-68", "women-21"], foot: "+214 −61", action: "Review" },
  { href: "issue.html?id=LX-131", icon: "s-prog", ctx: "LX-131", tag: { text: "urgent", high: true }, title: "Lease renewal drops the heartbeat under load", why: [["Assigned to you by "], ["abrar", true], [". Two runners lost their lease on ci #318."]], people: ["men-75"], foot: "Cycle 14 · due Fri", footMuted: true, action: "Open" },
  { href: "agent.html", icon: "d-agent", ctx: "Session 7f3b", tag: { text: "", live: true }, title: "Agent is ready to open a change request", why: [["It fixed "], ["LX-127", true], [" in 4 files and wants your approval before pushing."]], foot: "12 ops · 3 snapshots", footMuted: true, action: "Approve" },
  { href: "run.html?fail", icon: "d-fail", ctx: "ci #318 · main", tag: { text: "failed", high: true }, title: "test (macos) failed on main", why: [["queue::lease_renews_under_load", true], [" timed out after 30s."]], foot: "38 minutes ago", footMuted: true, action: "Logs" },
];

export const MY_WORK: { href: string; icon: IconId; title: string; val: string; live?: boolean }[] = [
  { href: "list.html?kind=cr", icon: "i-cr", title: "Change requests", val: "4" },
  { href: "list.html?kind=issues", icon: "d-issue", title: "Issues", val: "12" },
  { href: "run.html", icon: "i-actions", title: "Runs", val: "1 running", live: true },
  { href: "agent.html", icon: "d-agent", title: "Agent sessions", val: "2" },
  { href: "repo.html", icon: "i-repo", title: "Repositories", val: "9" },
  { href: "profile.html", icon: "i-users", title: "Organisations", val: "2" },
];

export const FAVOURITES: { href: string; repo: string; av: IconId | Person; ci: "run" | "ok" | "bad" | undefined; sub: string }[] = [
  { href: "repo.html", repo: "lorx/lorx", av: "d-mark", ci: "run", sub: "ci #319 running · feat/dag" },
  { href: "repo.html?repo=lorx/bit", repo: "lorx/bit", av: "i-terminal", ci: "ok", sub: "passed · v0.9.0 released yesterday" },
  { href: "repo.html?repo=lorx/runner-images", repo: "lorx/runner-images", av: "i-runner", ci: "bad", sub: "failed · ubuntu-24.04 image" },
  { href: "repo.html?repo=hallelx2/dotfiles", repo: "hallelx2/dotfiles", av: "men-32", ci: undefined, sub: "no runs · updated 3 days ago" },
];

export type Activity = { who: Person; line: [string, "b" | "o" | ""][]; small: string; commits?: [string, string][] };
export const RECENT: Activity[] = [
  { who: "women-21", line: [["tomi", "b"], [" pushed 3 commits to ", ""], ["feat/dag", "o"]], commits: [["a41c9e2", "Schedule ready jobs in topological order"], ["7d02b1f", "Cancel dependants when a job fails"], ["e5f8c30", "Planner tests for diamond graphs"]], small: "12 minutes ago" },
  { who: "women-68", line: [["anna", "b"], [" commented on ", ""], ["LX-123", "b"], [" “Workflow graph view”", ""]], small: "“The graph should collapse matrix jobs into one node.” · 40 minutes ago" },
  { who: "men-11", line: [["tobi", "b"], [" released ", ""], ["v0.9.0", "b"], [" of ", ""], ["lorx/bit", "o"]], small: "bit stack, faster clone, signed pushes · yesterday" },
  { who: "women-44", line: [["aliva", "b"], [" merged ", ""], ["#45", "b"], [" “Cache warm runners by image digest”", ""]], small: "Yesterday · lorx/lorx" },
];
/** Pull to refresh adds this once, then reports you're up to date. */
export const FRESH: Activity = { who: "women-68", line: [["anna", "b"], [" approved ", ""], ["#42", "b"], [" with one suggestion", ""]], small: "Just now · lorx/lorx" };
