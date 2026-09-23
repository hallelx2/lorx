// TEMPORARY: change request #42, copied from design-source/mobile/cr.html.
// Replaced by the lorx-server API (HAL-1455); delete this file with the swap.
export type Finding = { id: string; sev: "high" | "low"; loc: string; h: string; p: string; sug: ["add" | "del", number, string][] | null };
export type DiffLine = ["hunk" | "ctx" | "add" | "del", number, number, string, string?];
export type ChangedFile = { n: string; a: number; d: number; diff: DiffLine[] };

export const FINDINGS: Finding[] = [
  { id: "f1", sev: "high", loc: "planner.rs:85", h: "A job can start after its lease expired", p: "ready() skips jobs that are done but not ones whose lease lapsed, so a retried job can start twice. Check the lease before scheduling.",
    sug: [["del", 85, "    .filter(|j| !self.done.contains(j))"], ["add", 85, "    .filter(|j| !self.done.contains(j) && !self.leases.expired(j))"]] },
  { id: "f2", sev: "low", loc: "planner.rs:104", h: "failed is never read", p: "finish() records failures but ready() doesn’t consult them, so a cancelled dependant could still be scheduled.", sug: null },
  { id: "f3", sev: "low", loc: "planner_tests.rs:12", h: "Name the diamond test after what it proves", p: "diamond() → joins_wait_for_both_parents().", sug: null },
];

export const FILES: ChangedFile[] = [
  { n: "crates/lorx-actions/src/planner.rs", a: 88, d: 31, diff: [
    ["hunk", 0, 0, "@@ -80,14 +80,22 @@ impl Planner"],
    ["ctx", 80, 80, "    /// Jobs whose needs are all satisfied."],
    ["del", 81, 0, "    pub fn ready(&self) -> impl Iterator<Item = JobId> + '_ {"],
    ["del", 82, 0, "        self.graph.jobs().filter(|j| !self.done.contains(j))"],
    ["add", 0, 81, "    /// Jobs whose needs are all satisfied, in topological order."],
    ["add", 0, 82, "    pub fn ready(&self) -> Vec<JobId> {"],
    ["add", 0, 83, "        self.graph"],
    ["add", 0, 84, "            .topo()"],
    ["add", 0, 85, "            .filter(|j| !self.done.contains(j))", "f1"],
    ["add", 0, 86, "            .filter(|j| self.graph.needs(*j).all(|n| self.done.contains(&n)))"],
    ["add", 0, 87, "            .collect()"],
    ["ctx", 83, 88, "    }"],
    ["hunk", 0, 0, "@@ -98,6 +104,12 @@ impl Planner"],
    ["add", 0, 104, "    pub fn finish(&mut self, job: JobId, ok: bool) {"],
    ["add", 0, 105, "        if ok { self.done.insert(job); }"],
    ["add", 0, 106, "        else { self.failed.extend(self.graph.dependants(job)); }"],
    ["add", 0, 107, "    }"],
  ] },
  { n: "crates/lorx-actions/src/graph.rs", a: 54, d: 12, diff: [["hunk", 0, 0, "@@ -1,6 +1,18 @@"], ["add", 0, 12, "pub fn topo(&self) -> impl Iterator<Item = JobId> + '_ {"], ["add", 0, 13, "    // Kahn’s algorithm; ties broken by declaration order"], ["add", 0, 14, "    Topo::new(self)"], ["add", 0, 15, "}"]] },
  { n: "crates/lorx-actions/tests/planner_tests.rs", a: 48, d: 0, diff: [["hunk", 0, 0, "@@ -0,0 +1,48 @@"], ["add", 0, 12, "#[test]"], ["add", 0, 13, "fn diamond() {"], ["add", 0, 14, '    let p = plan("a -> b, a -> c, b -> d, c -> d");'], ["add", 0, 15, "    assert_eq!(p.ready(), vec![a]);"], ["add", 0, 16, "}"]] },
  { n: "crates/lorx-actions/src/lib.rs", a: 4, d: 2, diff: [["hunk", 0, 0, "@@ -3,4 +3,6 @@"], ["del", 3, 0, "mod planner;"], ["add", 0, 3, "pub mod graph;"], ["add", 0, 4, "pub mod planner;"]] },
  { n: ".lorx/workflows/ci.yml", a: 12, d: 10, diff: [["hunk", 0, 0, "@@ -14,10 +14,12 @@ jobs:"], ["ctx", 14, 14, "  test:"], ["del", 15, 0, "    after: build"], ["add", 0, 15, "    needs: build"], ["ctx", 16, 16, "    strategy:"]] },
  { n: "docs/actions/needs.md", a: 8, d: 6, diff: [["hunk", 0, 0, "@@ -1,6 +1,8 @@"], ["del", 1, 0, "Jobs run in the order you declare them."], ["add", 0, 1, "Jobs start as soon as everything in `needs:` has finished."], ["add", 0, 2, "Independent jobs run in parallel."]] },
];

/** What applying finding f1's suggestion changes in the diff. */
export const APPLY_F1: [string, string] = ["!self.done.contains(j))", "!self.done.contains(j) && !self.leases.expired(j))"];

export const CHECK_TIMES = ["4s", "38s", "11s", "42s", "51s", "18s"];

export const METHODS: Record<"squash" | "merge" | "rebase", [string, string]> = {
  squash: ["Planner: run jobs as a DAG (#42)", "One commit on main. 3 commits squashed, co-authored by anna."],
  merge: ["Merge #42 from feat/dag", "A merge commit keeps all 3 commits from feat/dag."],
  rebase: ["3 commits rebased onto main", "No merge commit. Each commit is replayed and re-signed."],
};
