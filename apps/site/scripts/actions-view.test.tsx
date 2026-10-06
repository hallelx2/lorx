// Renders ActionsHomeView (/actions) with crafted data: counts cut off by one repository's
// 100-run limit, repositories whose runs could not be read, and a ?repo= that matches nothing
// (the review of PR #76), and which job a run's page opens on (RunView's pickJob). Run: bun run
// test:actions-view
// @ts-expect-error bun:test is Bun's own module; the site does not install Bun's type declarations.
import { mock } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import type { RepoRuns } from "@/module/actions/data.server";

// Rendered outside Next: the client leaves' router is a stub.
mock.module("next/navigation", () => ({ useRouter: () => ({ refresh() {}, push() {} }) }));
const { ActionsHomeView } = await import("@/module/actions/views/ActionsHomeView");
const { pickJob } = await import("@/module/actions/views/RunView");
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
  }) as Run;
const repo = (name: string, runs: Run[], failed = false): RepoRuns => ({ owner: "me", name, defaultBranch: "main", canRun: true, runs, failed });

let bad = 0;
const check = (ok: boolean, what: string) => {
  console.log(`${ok ? "PASS" : "FAIL"} ${what}`);
  if (!ok) bad++;
};
const text = (html: string) => html.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");

// 1. One busy repository cut off at 100 runs, all inside the week, plus a quiet one with 5.
const busy = repo("busy", Array.from({ length: 100 }, (_, i) => run(300 - i, i * 0.5)));
const quiet = repo("quiet", Array.from({ length: 5 }, (_, i) => run(5 - i, 30 + i)));
let t = text(renderToStaticMarkup(<ActionsHomeView repos={[busy, quiet]} query={{}} now={now} />));
check(/Runs this week\s+105\+/.test(t), "a repository cut off inside the week makes the week's count a lower bound (105+)");
check(!/on last week/.test(t), "and draws no week-on-week trend from cut-off data");

// Not cut off: 100 runs spread over months, so the week's count is exact.
const old = repo("old", Array.from({ length: 100 }, (_, i) => run(100 - i, i * 48)));
t = text(renderToStaticMarkup(<ActionsHomeView repos={[old]} query={{}} now={now} />));
check(/Runs this week\s+4\s/.test(t), "100 runs spread over months: the week's count is exact (4)");

// 2. A repository whose runs could not be read is named, not filed under "no runs yet".
t = text(renderToStaticMarkup(<ActionsHomeView repos={[quiet, repo("flaky", [], true), repo("empty", [])]} query={{}} now={now} />));
check(t.includes("Couldn't read the runs of me/flaky") || t.includes("Couldn&#x27;t read the runs of me/flaky"), "an unreadable repository is named in a notice");
check(/1 repository has no runs yet/.test(t), "and is not counted among repositories without runs");

// 3. A ?repo= that matches nothing says so instead of showing everything.
t = text(renderToStaticMarkup(<ActionsHomeView repos={[quiet]} query={{ repo: "me/nope" }} now={now} />));
check(t.includes("No runs for me/nope") && !t.includes("ci #5"), "an unmatched ?repo= shows that it matched nothing, and no runs");

// 4. The sparklines: one bar per day for the last 7, today last and highlighted (HAL-1751).
// Today (2026-09-28, noon) has 3 runs (2 passed, 1 failed), yesterday none, 2 days ago 1.
const spark = repo("spark", [run(40, 1), run(39, 2), run(38, 3, "failed"), run(37, 50)]);
const html = renderToStaticMarkup(<ActionsHomeView repos={[spark]} query={{}} now={now} />);
const sparks = [...html.matchAll(/<div class="spark"[^>]*>(.*?)<\/div>/g)].map((m) => m[1]);
check(sparks.length === 4, `each of the four tiles has a sparkline (${sparks.length})`);
const bars = (i: number) => [...sparks[i].matchAll(/<i([^>]*)>/g)].map((m) => ({ cls: /class="([^"]*)"/.exec(m[1])?.[1] ?? "", value: /data-value="([^"]*)"/.exec(m[1])?.[1] ?? "" }));
const runsPerDay = bars(0).map((b) => b.value).join(",");
check(runsPerDay === "0,0,0,0,1,0,3", `runs per day, oldest first, today last (${runsPerDay})`);
check(bars(0).length === 7 && bars(0)[6].cls.includes("hi"), "seven bars, today's highlighted");
const passPerDay = bars(3).map((b) => b.value).join(",");
check(passPerDay === ",,,,100,,67", `pass rate per day, empty where nothing finished (${passPerDay})`);
check(bars(3)[5].cls.includes("none") && !bars(0)[5].cls.includes("none"), "a day with nothing to measure is an empty slot; a day with 0 runs is a bar");

// 5. Review of #77. A busy repository whose latest 100 runs span only the last ~2 days: the
// older days have no data (unread), not zero runs.
const burst = repo("burst", Array.from({ length: 100 }, (_, i) => run(500 - i, i * 0.45)));
const bh = renderToStaticMarkup(<ActionsHomeView repos={[burst]} query={{}} now={now} />);
const bs = [...bh.matchAll(/<div class="spark"[^>]*>(.*?)<\/div>/g)].map((m) => m[1]);
const bb = [...bs[0].matchAll(/<i([^>]*)>/g)].map((m) => ({ cls: /class="([^"]*)"/.exec(m[1])?.[1] ?? "", value: /data-value="([^"]*)"/.exec(m[1])?.[1] ?? "" }));
check(bb.slice(0, 5).every((b) => b.cls.includes("none") && b.value === ""), `days older than the runs read show no data, not 0 (${bb.map((b) => b.value || "·").join(",")})`);

// Pass rate is drawn against 100%, not against the week's best day: a 60% day is 60% tall.
const sixty = repo("sixty", [run(10, 1), run(9, 2), run(8, 3), run(7, 4, "failed"), run(6, 5, "failed")]);
const sh = renderToStaticMarkup(<ActionsHomeView repos={[sixty]} query={{}} now={now} />);
const passBar = [...[...sh.matchAll(/<div class="spark"[^>]*>(.*?)<\/div>/g)][3][1].matchAll(/<i([^>]*)>/g)].at(-1)?.[1] ?? "";
check(/height:60%/.test(passBar), `a 60% day draws 60% tall (${/height:([^;"]+)/.exec(passBar)?.[1]})`);

// The bars are rolling 24-hour windows, so they add up to "Runs this week" (7×24 hours): a run
// 6.9 days old is in the first bar and in the count.
const edge = repo("edge", [run(3, 1), run(2, 24 * 6.9)]);
const eh = renderToStaticMarkup(<ActionsHomeView repos={[edge]} query={{}} now={now} />);
const eb = [...[...eh.matchAll(/<div class="spark"[^>]*>(.*?)<\/div>/g)][0][1].matchAll(/data-value="([^"]*)"/g)].map((m) => Number(m[1] || 0));
check(eb.reduce((a, b) => a + b, 0) === 2 && /Runs this week\s+2/.test(text(eh)), `the bars add up to the week's count (${eb.join(",")})`);

// A run that failed fast (HAL-2145): its page opens on the job that failed, not on one planned
// before it that the failure cancelled.
const job = (key: string, status: string) => ({ key, status }) as Job;
const failedFast = [job("lint", "passed"), job("test (os=linux)", "cancelled"), job("test (os=macos)", "failed"), job("deploy", "not_run")];
check(pickJob(failedFast, null)?.key === "test (os=macos)", "a run that failed fast opens on the job that failed");
check(pickJob(failedFast, "lint")?.key === "lint", "the job asked for still wins");
check(pickJob([job("a", "passed"), job("b", "cancelled"), job("c", "running")], null)?.key === "b", "with nothing failed, a cancelled job comes first");

process.exit(bad ? 1 : 0);
