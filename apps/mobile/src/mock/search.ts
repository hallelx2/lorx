// TEMPORARY: the search index, copied from design-source/mobile/search.html.
// Replaced by the lorx-server search API (HAL-1455); delete this file with the swap.
import type { IconId } from "@/ui/Icon";
import type { Person } from "@/ui/people";

export type Hit = { g: string; t: string; s: string; ic?: IconId; img?: Person; code?: [number, string]; href: string; repo?: boolean; tags?: string };

export const DATA: Hit[] = [
  { g: "Repositories", t: "lorx/lorx", s: "The forge: server, planner, runners and review engine", ic: "d-mark", href: "repo.html", repo: true },
  { g: "Repositories", t: "lorx/bit", s: "The bit command line · v0.9.0", ic: "i-terminal", href: "repo.html?repo=lorx/bit" },
  { g: "Repositories", t: "lorx/runner-images", s: "Warm pool images for Linux and macOS", ic: "i-runner", href: "repo.html?repo=lorx/runner-images" },
  { g: "Code", t: "crates/lorx-server/src/queue.rs", s: "lorx/lorx", code: [11, "pub fn renew_lease(&self, job: JobId, ttl: Duration) -> Result<Lease> {"], href: "code.html?path=crates/lorx-server/src/queue.rs&line=11", repo: true },
  { g: "Code", t: "crates/lorx-actions/src/planner.rs", s: "lorx/lorx", code: [20, ".filter(|j| !self.done.contains(j))"], href: "code.html?path=crates/lorx-actions/src/planner.rs&line=20", repo: true, tags: "planner lease ready" },
  { g: "Code", t: "crates/lorx-runner/src/heartbeat.rs", s: "lorx/lorx", code: [4, "// renew the lease at half its ttl so one missed beat is survivable"], href: "code.html?path=crates/lorx-runner/src/heartbeat.rs&line=4", repo: true },
  { g: "Change requests", t: "#42 Planner: run jobs as a DAG", s: "anna · open · review requested", ic: "i-cr", href: "cr.html", repo: true, tags: "is:open author:anna planner dag" },
  { g: "Change requests", t: "#45 Cache warm runners by image digest", s: "aliva · merged yesterday", ic: "i-merge", href: "cr.html", repo: true, tags: "runner cache" },
  { g: "Change requests", t: "#44 Lease heartbeat jitter", s: "anna · open · draft", ic: "i-cr", href: "cr.html", repo: true, tags: "is:open author:anna lease heartbeat" },
  { g: "Issues", t: "LX-131 Lease renewal drops the heartbeat under load", s: "Urgent · assigned to you", ic: "s-prog", href: "issue.html?id=LX-131", repo: true },
  { g: "Issues", t: "LX-123 Workflow graph view", s: "In progress · anna", ic: "s-prog", href: "issue.html", repo: true },
  { g: "Issues", t: "LX-127 Planner ignores needs: on matrix jobs", s: "In review · agent session 7f3b", ic: "s-rev", href: "issue.html?id=LX-127", repo: true },
  { g: "Runs", t: "ci #318 failed on main", s: "test (macos) · lease_renews_under_load", ic: "d-fail", href: "run.html?fail", repo: true, tags: "run:failed branch:main lease" },
  { g: "Runs", t: "ci #319 running on feat/dag", s: "started by tomi", ic: "d-run", href: "run.html", repo: true, tags: "run:running dag" },
  { g: "People", t: "anna", s: "Anna Okafor · maintainer", img: "women-68", href: "profile.html?u=anna" },
  { g: "People", t: "abrar", s: "Abrar Hossain · runners", img: "men-75", href: "profile.html?u=abrar" },
];

export const JUMP: { href: string; ic: IconId; t: string; s: string }[] = [
  { href: "cr.html", ic: "i-cr", t: "Review #42", s: "anna is waiting" },
  { href: "run.html", ic: "i-actions", t: "ci #319", s: "running on feat/dag" },
  { href: "issue.html", ic: "s-prog", t: "LX-123", s: "in progress" },
  { href: "agent.html", ic: "d-agent", t: "Session 7f3b", s: "waiting for you" },
];

export const TRY: [string, string][] = [
  ["is:open author:anna", "Change requests anna opened"],
  ["lang:rust lease", "Code that mentions lease"],
  ["run:failed branch:main", "Failed runs on main"],
];

export const RECENT = ["lease", "planner dag", "author:tomi"];
