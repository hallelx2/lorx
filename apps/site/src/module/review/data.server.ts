// Lorx Review data for server components (HAL-2270): a review of two commits, the rule catalog,
// and the CI runs on a commit. All from lorx-server with the visitor's cookie: the review is the
// engine's own report, the same as `bit review --json` (HAL-2269), never sample data.
import "server-only";
import { createServerLorxClient } from "@/lib/api.server";
import type { RunDetail } from "@/module/actions/format";
import type { Report, RuleInfo } from "./format";

type Res<T> = { data?: T; error?: unknown; response: Response };

/** A review, or why there isn't one (the page shows the reason; it never invents a review). */
export type ReviewResult = { report: Report; error?: undefined } | { report?: undefined; error: string };

function message(what: string, res: Res<unknown>): string {
  const e = (res.error as { error?: { message?: string } } | undefined)?.error;
  return `${what} answered ${res.response.status}${e?.message ? `: ${e.message}` : ""}`;
}

/** `head` against `base` (`base` left out: against where it left the default branch). */
export async function loadReview(owner: string, repo: string, head: string, base?: string | null): Promise<ReviewResult> {
  const client = await createServerLorxClient();
  const res = await client.GET("/api/v1/repos/{owner}/{repo}/review", {
    params: { path: { owner, repo }, query: { head, ...(base ? { base } : {}) } },
  });
  // openapi-fetch widens the schema's one tuple (a measurement's interval) to number[]; the JSON is the same.
  if (res.response.ok && res.data) return { report: res.data as Report };
  return { error: message("The review", res) };
}

/** Every built-in rule, from the engine. */
export async function loadRules(): Promise<RuleInfo[] | { error: string }> {
  const client = await createServerLorxClient();
  const res = await client.GET("/api/v1/review/rules");
  if (res.response.ok && res.data) return res.data;
  return { error: message("The rule catalog", res) };
}

/** The runs on `commit`, each with its jobs: the head branch's latest runs, kept to that commit.
 *  The API filters by branch, not commit, so this reads the newest 50 and keeps the matches. */
export async function runsOnCommit(owner: string, repo: string, branch: string, commit: string): Promise<RunDetail[] | { error: string }> {
  const client = await createServerLorxClient();
  const res = await client.GET("/api/v1/repos/{owner}/{repo}/runs", {
    params: { path: { owner, repo }, query: { branch, limit: 50 } },
  });
  if (!res.response.ok || !res.data) return { error: message("The runs", res) };
  const runs = res.data.items.filter((r) => r.commit === commit).slice(0, 10);
  const details = await Promise.all(
    runs.map((r) => client.GET("/api/v1/repos/{owner}/{repo}/runs/{number}", { params: { path: { owner, repo, number: r.number } } })),
  );
  // A run whose detail didn't load still shows, without its jobs.
  return runs.map((r, i) => details[i].data ?? { ...r, jobs: [], checks: { checks: [], deployments: [] }, linear_issues: [] });
}
