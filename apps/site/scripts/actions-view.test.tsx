// Renders ActionsHomeView (/actions) with crafted data: counts cut off by one repository's
// 100-run limit, repositories whose runs could not be read, and a ?repo= that matches nothing
// (the review of PR #76). Run: bun run test:actions-view
// @ts-expect-error bun:test is Bun's own module; the site does not install Bun's type declarations.
import { mock } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import type { RepoRuns } from "@/module/actions/data.server";

// Rendered outside Next: the client leaves' router is a stub.
mock.module("next/navigation", () => ({ useRouter: () => ({ refresh() {}, push() {} }) }));
const { ActionsHomeView } = await import("@/module/actions/views/ActionsHomeView");
import type { Run } from "@/module/actions/format";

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

process.exit(bad ? 1 : 0);
