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

export const TRIGGERS = ["push", "manual", "schedule", "change_request"] as const;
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

/**
 * Each repository's latest run, six requests at a time, newest activity first. A repository
 * whose runs cannot be read (a transient error) shows as having none rather than failing the page.
 */
export async function latestRuns(
  repos: { owner: { username: string }; name: string; visibility: string; empty: boolean }[],
): Promise<{ owner: string; name: string; visibility: string; latest: Run | null; failed: boolean }[]> {
  const client = await createServerLorxClient();
  const out = new Array<{ owner: string; name: string; visibility: string; latest: Run | null; failed: boolean }>(repos.length);
  let next = 0;
  const worker = async () => {
    while (next < repos.length) {
      const i = next++;
      const r = repos[i];
      const base = { owner: r.owner.username, name: r.name, visibility: r.visibility };
      if (r.empty) {
        out[i] = { ...base, latest: null, failed: false };
        continue;
      }
      const res = await client.GET("/api/v1/repos/{owner}/{repo}/runs", {
        params: { path: { owner: base.owner, repo: base.name }, query: { limit: 1 } },
      });
      out[i] = { ...base, latest: res.response.ok && res.data ? (res.data.items[0] ?? null) : null, failed: !res.response.ok };
    }
  };
  await Promise.all(Array.from({ length: Math.min(6, repos.length) }, worker));
  return out.sort((a, b) => Date.parse(b.latest?.created_at ?? "0") - Date.parse(a.latest?.created_at ?? "0"));
}
