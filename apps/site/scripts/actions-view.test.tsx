// Renders the Actions screens with crafted data: counts cut off by one repository's
// 100-run limit, repositories whose runs could not be read, and a ?repo= that matches nothing
// (the review of PR #76), the numbers and squares drawn from runs, and which job a run's page
// opens on (pickJob). Run: bun run test:actions-view
// @ts-expect-error bun:test is Bun's own module; the site does not install Bun's type declarations.
import { mock } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import type { RepoRuns } from "@/module/actions/data.server";

// Rendered outside Next: the client leaves' router is a stub.
mock.module("next/navigation", () => ({
  useRouter: () => ({ refresh() {}, push() {} }),
  usePathname: () => "/actions",
  useSearchParams: () => new URLSearchParams(),
  useParams: () => ({}),
  redirect() {},
  notFound() {},
}));
const { ActionsHomeView } = await import("@/module/actions/views/ActionsHomeView");
const { pickJob } = await import("@/module/actions/views/RunView");
const { groupLog } = await import("@/module/actions/client/JobLog");
const { weekStats } = await import("@/module/actions/stats");
const { Strip, runKind } = await import("@/module/app/components/State");
import type { Job, Run } from "@/module/actions/format";

const now = Date.parse("2026-09-28T12:00:00Z");
const run = (n: number, hoursAgo: number, status = "passed"): Run =>
  ({
    number: n,
    workflow: "ci",
    trigger: "push",
    commit: "0123456789abcdef0123456789abcdef01234567",
    status,
    attempt: 1,
    problems: [],
    created_at: new Date(now - hoursAgo * 3600_000).toISOString(),
    started_at: new Date(now - hoursAgo * 3600_000 + 5000).toISOString(),
    finished_at: new Date(now - hoursAgo * 3600_000 + 35000).toISOString(),
    branch: "main",
    actor: "me",
    title: "a change",
    source: { kind: "push" },
    jobs_summary: [{ key: "test", level: 0, status }],
    left_out: [],
    steps: 4,
    steps_cached: 1,
  }) as Run;
const repo = (name: string, runs: Run[], failed = false): RepoRuns => ({ owner: "me", name, defaultBranch: "main", canRun: true, runs, failed });

let bad = 0;
const check = (ok: boolean, what: string) => {
  console.log(`${ok ? "PASS" : "FAIL"} ${what}`);
  if (!ok) bad++;
};
const text = (html: string) => html.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");

// 1. A repository whose runs could not be read is named, not filed under "no runs yet".
const quiet = repo("quiet", Array.from({ length: 5 }, (_, i) => run(5 - i, 30 + i)));
let t = text(renderToStaticMarkup(<ActionsHomeView repos={[quiet, repo("flaky", [], true), repo("empty", [])]} query={{}} now={now} />));
check(/Couldn(&#x27;|')t read the runs of me\/flaky/.test(t), "an unreadable repository is named in a notice");
check(/1 repository has no runs yet/.test(t), "and is not counted among repositories without runs");

// 2. A ?repo= that matches nothing says so instead of showing everything.
t = text(renderToStaticMarkup(<ActionsHomeView repos={[quiet]} query={{ repo: "me/nope" }} now={now} />));
check(t.includes("No runs for me/nope") && !t.includes("ci #5"), "an unmatched ?repo= shows that it matched nothing, and no runs");

// 3. The week's numbers. One busy repository cut off at 100 runs, all inside the week, plus 5.
const busy = Array.from({ length: 100 }, (_, i) => run(300 - i, i * 0.5));
let w = weekStats([busy, quiet.runs], now);
check(w.runs === 105 && w.atLeast, "a repository cut off inside the week makes the count a lower bound (105+)");
check(w.change === null, "and gives no week-on-week change from cut-off data");
w = weekStats([Array.from({ length: 100 }, (_, i) => run(100 - i, i * 48))], now);
check(w.runs === 4 && !w.atLeast, "100 runs spread over months: the week's count is exact (4)");
w = weekStats([[run(4, 1), run(3, 2), run(2, 24 * 8)]], now);
check(w.change === 100, `two runs after one the week before is +100% (${w.change})`);
check(w.cached === 25 && w.median === 30, `the cached share is of steps, the median of finished runs (${w.cached}%, ${w.median}s)`);
check(weekStats([[]], now).cached === null && weekStats([[]], now).median === null, "with no runs there is no share and no median, not 0");

// 4. A run's squares: one per job, by level, with the jobs it left out last; and what it says.
const one = renderToStaticMarkup(<Strip run={{ jobs_summary: [{ key: "a", level: 0, status: "passed" }, { key: "b", level: 1, status: "failed" }, { key: "c", level: 1, status: "cached" }], left_out: [{ job: "docs", reason: "no changes under docs/**" }] }} />);
check([...one.matchAll(/<i class="(\w)"/g)].map((m) => m[1]).join("") === "rfco" && (one.match(/<b>/g) ?? []).length === 2, "squares: ran, failed, cached, left out, with a gap between levels");
check(one.includes('aria-label="3 jobs, 1 left out"'), "and the strip says so in words");
check(runKind({ status: "passed", steps: 3, steps_cached: 3 }) === "cached" && runKind({ status: "passed", steps: 3, steps_cached: 2 }) === "passed" && runKind({ status: "passed", steps: 0, steps_cached: 0 }) === "passed", "a run is drawn as cached only when every step came from the cache");

// A run that failed fast (HAL-2145): its page opens on the job that failed, not on one planned
// before it that the failure cancelled.
const job = (key: string, status: string) => ({ key, status }) as Job;
const failedFast = [job("lint", "passed"), job("test (os=linux)", "cancelled"), job("test (os=macos)", "failed"), job("deploy", "not_run")];
check(pickJob(failedFast, null)?.key === "test (os=macos)", "a run that failed fast opens on the job that failed");
check(pickJob(failedFast, "lint")?.key === "lint", "the job asked for still wins");
check(pickJob([job("a", "passed"), job("b", "cancelled"), job("c", "running")], null)?.key === "b", "with nothing failed, a cancelled job comes first");

// #170: a failed step that printed nothing still has to show why it failed.
const quietFail = {
  status: "failed",
  steps: [{ name: "this step fails", outcome: "failed", seconds: 0 }],
} as Job;
const quietGroups = groupLog(
  [
    { seq: 1, line: "▶ this step fails", at: "" },
    { seq: 2, line: "■ this step fails: failed (exit 1) after 0.0s", at: "" },
  ],
  quietFail,
);
check(
  quietGroups.find((g) => g.name === "this step fails")?.lines.some((l) => l.text.includes("exit 1")) === true,
  "a failed step that printed nothing still shows its exit",
);

const twoSteps = {
  status: "failed",
  steps: [
    { name: "first", outcome: "passed", seconds: 0 },
    { name: "second", outcome: "failed", seconds: 0 },
  ],
} as Job;
const twoGroups = groupLog(
  [
    { seq: 1, line: "▶ first", at: "" },
    { seq: 2, line: "ok", at: "" },
    { seq: 3, line: "▶ second", at: "" },
    { seq: 4, line: "■ first: passed after 0.0s", at: "" },
    { seq: 5, line: "■ second: failed (exit 1) after 0.0s", at: "" },
  ],
  twoSteps,
);
check(
  twoGroups.find((g) => g.name === "first")?.lines.every((l) => !l.text.startsWith("■")) === true,
  "a passing step does not gain an outcome line",
);
check(
  twoGroups.find((g) => g.name === "second")?.lines.some((l) => l.text.includes("exit 1")) === true,
  "the failed step's outcome stays on that step",
);

// 5. The clock function: sub-second runs show "<1s" instead of "0m 00s".
const { clock } = await import("@/module/actions/components/RunsTable");
check(clock(0.3) === "<1s", "sub-second duration shows <1s");
check(clock(0) === "<1s", "a finished run whose timestamps match still shows <1s");
check(clock(0.5) === "0m 01s", "0.5s rounds to 1s");
check(clock(65) === "1m 05s", "65s is 1m 05s");
check(clock(3661) === "1h 01m", "3661s is 1h 01m");
check(clock(null) === "", "null returns empty string");
check(clock(undefined) === "", "undefined returns empty string");
check(clock(-1) === "", "negative returns empty string");

process.exit(bad ? 1 : 0);
