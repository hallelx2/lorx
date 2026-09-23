// TEMPORARY: the inbox's notifications, copied from design-source/mobile/inbox.html.
// Replaced by the lorx-server API (HAL-1455); delete this file with the swap.
import type { IconId } from "@/ui/Icon";
import type { Person } from "@/ui/people";

export type Kind = "review" | "agent" | "assigned" | "ci" | "mention";
export type Item = { id: number; day: "Today" | "Yesterday"; k: Kind; who?: Person; kind?: IconId; sq?: IconId; ctx: string; t: string; p: string; time: string; href: string; unread: boolean };

export const ITEMS: Item[] = [
  { id: 1, day: "Today", k: "review", who: "women-68", kind: "i-cr", ctx: "lorx/lorx #42", t: "anna requested your review", p: "Planner: run jobs as a DAG. 1 high finding from the review engine in planner.rs.", time: "9m", href: "cr.html", unread: true },
  { id: 2, day: "Today", k: "agent", sq: "d-agent", ctx: "Session 7f3b", t: "Approve pushing fix/lx-127", p: "The agent changed 4 files and all tests pass in its sandbox. It will open #48 when you approve.", time: "14m", href: "agent.html", unread: true },
  { id: 3, day: "Today", k: "assigned", who: "men-75", kind: "s-prog", ctx: "LX-131 · urgent", t: "abrar assigned you LX-131", p: "Lease renewal drops the heartbeat under load.", time: "32m", href: "issue.html?id=LX-131", unread: true },
  { id: 4, day: "Today", k: "ci", sq: "d-fail", ctx: "ci #318 · main", t: "test (macos) failed", p: "queue::lease_renews_under_load timed out after 30s. 5 of 6 jobs passed.", time: "38m", href: "run.html?fail", unread: true },
  { id: 5, day: "Today", k: "mention", who: "women-21", kind: "i-chat", ctx: "LX-123", t: "tomi mentioned you", p: "@hallelx2 can the graph collapse matrix jobs into one node? Screens attached.", time: "1h", href: "issue.html", unread: true },
  { id: 6, day: "Yesterday", k: "review", who: "women-44", kind: "i-merge", ctx: "lorx/lorx #45", t: "aliva merged your change request", p: "Cache warm runners by image digest.", time: "Tue", href: "cr.html", unread: false },
  { id: 7, day: "Yesterday", k: "mention", who: "men-11", kind: "d-tag", ctx: "lorx/bit v0.9.0", t: "tobi published a release you watch", p: "bit stack, faster clone and signed pushes.", time: "Tue", href: "repo.html?repo=lorx/bit", unread: false },
  { id: 8, day: "Yesterday", k: "ci", sq: "d-okc", ctx: "ci #317 · feat/dag", t: "All checks passed", p: "6 jobs in 1m 31s on the warm pool.", time: "Tue", href: "run.html", unread: false },
];

export const FILTERS: [string, string][] = [
  ["all", "All"],
  ["review", "Review requests"],
  ["assigned", "Assigned"],
  ["mention", "Mentions"],
  ["ci", "Runs"],
  ["agent", "Agents"],
  ["saved", "Saved"],
];
