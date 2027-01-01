// Actions data for server components: a repository's runs, one run with its jobs, and its
// workflow files, read from lorx-server with the visitor's cookie. The API answers what the
// viewer may see; a 404 is the page's not-found.
import "server-only";
import { notFound } from "next/navigation";
import { createServerLorxClient } from "@/lib/api.server";
import { getBlob, getTree } from "@/module/code/data.server";
import { highlightLines } from "@/module/code/highlight.server";
import type { Run, RunDetail } from "./format";

type Res<T> = { data?: T; error?: unknown; response: Response };

function take<T>(what: string, res: Res<T>): T {
  if (res.response.ok && res.data !== undefined) return res.data;
  if (res.response.status === 404) notFound();
  const e = (res.error as { error?: { code?: string; message?: string } } | undefined)?.error;
  throw new Error(`${what} answered ${res.response.status} ${e?.code ?? ""}: ${e?.message ?? ""}`);
}

const pp = (owner: string, repo: string) => ({ path: { owner, repo } });

/** The statuses the list can filter on; the API takes one at a time. */
export const STATUS_FILTERS = ["failed", "running", "queued", "passed", "cancelled", "error"] as const;
export type StatusFilter = (typeof STATUS_FILTERS)[number];

export const TRIGGERS = ["push", "change_request", "github", "manual", "schedule"] as const;
export type TriggerFilter = (typeof TRIGGERS)[number];

export type RunsQuery = { status?: StatusFilter; branch?: string; workflow?: string; trigger?: TriggerFilter; before?: number };
export type RunsPage = { runs: Run[]; nextBefore: number | null };

/**
 * A page of runs, newest first. The API filters by status and branch; workflow and trigger
 * filters are applied here, reading up to five pages so a rare one still fills the page.
 */
export async function listRuns(owner: string, repo: string, q: RunsQuery, pageSize = 30): Promise<RunsPage> {
  const client = await createServerLorxClient();
  const runs: Run[] = [];
  let before = q.before;
  const local = !!(q.workflow || q.trigger);
  const keep = (r: Run) => (!q.workflow || r.workflow === q.workflow) && (!q.trigger || r.trigger === q.trigger);
  for (let page = 0; page < (local ? 5 : 1); page++) {
    const data = take(
      "GET runs",
      await client.GET("/api/v1/repos/{owner}/{repo}/runs", {
        params: {
          ...pp(owner, repo),
          query: { status: q.status, branch: q.branch, before, limit: local ? 100 : pageSize },
        },
      }),
    );
    for (const [i, r] of data.items.entries()) {
      if (keep(r)) runs.push(r);
      if (runs.length === pageSize) {
        // Full on this API page's last run: only the API knows whether older runs exist.
        const last = i === data.items.length - 1;
        return { runs, nextBefore: last ? (data.next_before ?? null) : r.number };
      }
    }
    before = data.next_before ?? undefined;
    if (before === undefined) break;
  }
  return { runs, nextBefore: before ?? null };
}

/** The latest 100 runs, unfiltered: what the numbers at the top and the workflow list read. */
export async function recentRuns(owner: string, repo: string): Promise<Run[]> {
  const client = await createServerLorxClient();
  const data = take(
    "GET runs",
    await client.GET("/api/v1/repos/{owner}/{repo}/runs", { params: { ...pp(owner, repo), query: { limit: 100 } } }),
  );
  return data.items;
}

export async function getRun(owner: string, repo: string, n: number): Promise<RunDetail> {
  const client = await createServerLorxClient();
  return take(
    "GET run",
    await client.GET("/api/v1/repos/{owner}/{repo}/runs/{number}", { params: { path: { owner, repo, number: n } } }),
  );
}

export type WorkflowFile = {
  /** The workflow's name: its file name without `.yml` (`ci` for the legacy `.lorx/ci.yml`). */
  name: string;
  path: string;
  /** Highlighted lines (HTML), or null when the file is too big or not text. */
  lines: string[] | null;
  legacy: boolean;
};

const YAML = /\.ya?ml$/i;

/**
 * The workflows at `ref`: every `.lorx/actions/*.yml`, and `.lorx/ci.yml` as `ci` when there is
 * no `.lorx/actions/ci.yml` (the server reads it the same way, with a warning).
 */
export async function listWorkflows(owner: string, repo: string, ref: string): Promise<WorkflowFile[]> {
  const out: WorkflowFile[] = [];
  const dir = await getTree(owner, repo, ref, ".lorx/actions", true);
  const files = dir && dir !== "empty" ? dir.entries.filter((e) => e.kind === "file" && YAML.test(e.name)) : [];
  for (const f of files.sort((a, b) => a.name.localeCompare(b.name))) {
    out.push(await read(owner, repo, ref, f.path, f.name.replace(YAML, ""), false));
  }
  if (!out.some((w) => w.name === "ci")) {
    const top = await getTree(owner, repo, ref, ".lorx", true);
    const legacy = top && top !== "empty" ? top.entries.find((e) => e.kind === "file" && e.name === "ci.yml") : undefined;
    if (legacy) out.unshift(await read(owner, repo, ref, legacy.path, "ci", true));
  }
  return out;
}

async function read(owner: string, repo: string, ref: string, path: string, name: string, legacy: boolean): Promise<WorkflowFile> {
  const blob = await getBlob(owner, repo, ref, path, true);
  const lines = blob && !blob.binary && blob.text != null ? highlightLines(blob.text.replace(/\n$/, ""), "yaml") : null;
  return { name, path, lines, legacy };
}

/** One of the account's repositories, with its latest runs (up to 100, newest first). */
export type RepoRuns = {
  owner: string;
  name: string;
  defaultBranch: string;
  canRun: boolean;
  runs: Run[];
  /** Its runs could not be read (a transient error): shown, not hidden. */
  failed: boolean;
};

/**
 * The latest 100 runs of each repository, six requests at a time. Repositories come back in
 * the order of their newest run; those with none at the end. The API lists runs per repository
 * only, so the account's dashboard is assembled from these.
 */
export async function accountRuns(
  repos: { owner: { username: string }; name: string; default_branch: string; empty: boolean; viewer: { can: string[] } }[],
): Promise<RepoRuns[]> {
  const client = await createServerLorxClient();
  const out = new Array<RepoRuns>(repos.length);
  let next = 0;
  const worker = async () => {
    while (next < repos.length) {
      const i = next++;
      const r = repos[i];
      const base = { owner: r.owner.username, name: r.name, defaultBranch: r.default_branch, canRun: r.viewer.can.includes("push") };
      if (r.empty) {
        out[i] = { ...base, runs: [], failed: false };
        continue;
      }
      // A dropped request is this repository's failure, not the whole page's.
      const res = await client
        .GET("/api/v1/repos/{owner}/{repo}/runs", { params: { path: { owner: base.owner, repo: base.name }, query: { limit: 100 } } })
        .catch(() => null);
      out[i] = { ...base, runs: res?.data?.items ?? [], failed: !res?.data };
    }
  };
  await Promise.all(Array.from({ length: Math.min(6, repos.length) }, worker));
  const newest = (x: RepoRuns) => (x.runs.length ? Date.parse(x.runs[0].created_at) : -Infinity);
  return out.sort((a, b) => newest(b) - newest(a) || a.name.localeCompare(b.name));
}

