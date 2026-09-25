// Server-side loading for the change request screens: one API call per thing a screen shows,
// in parallel, with the visitor's session. A repository or request the visitor cannot see is a
// 404 (the API answers the same for both), and a session that ended mid-visit goes to sign in.
import "server-only";
import { notFound, redirect } from "next/navigation";
import { createServerLorxClient } from "@/lib/api.server";
import { signInUrl } from "@/lib/session.server";
import type { CrCommits, CrDetail, CrFiles, CrList, Conflicts, ListState, Ref, Repo, Review, Sort, ThreadList, Comparison } from "./types";

type Res<T> = { data?: T; error?: unknown; response: Response };

/** An error answer's code and message, for the screens that show them in place. */
export type LoadError = { status: number; code: string; message: string };

function errorOf(res: Res<unknown>): LoadError {
  const e = (res.error as { error?: { code?: string; message?: string } } | undefined)?.error;
  return { status: res.response.status, code: e?.code ?? "unknown", message: e?.message ?? `Lorx answered ${res.response.status}.` };
}

/** The data, or: 404 → the not-found page, 401 → sign in and back to `here`, anything else throws. */
function must<T>(res: Res<T>, here: string): T {
  if (res.response.ok && res.data !== undefined) return res.data;
  if (res.response.status === 404) notFound();
  if (res.response.status === 401) redirect(signInUrl(here));
  const e = errorOf(res);
  throw new Error(`${res.response.url || "API"} answered ${e.status} ${e.code}: ${e.message}`);
}

/** The data, or the error to show in place (for parts of a page that can fail on their own). */
function either<T>(res: Res<T>): { data: T; error?: undefined } | { data?: undefined; error: LoadError } {
  if (res.response.ok && res.data !== undefined) return { data: res.data };
  return { error: errorOf(res) };
}

const repoPathParams = (owner: string, repo: string) => ({ path: { owner, repo } });

export async function loadRepo(owner: string, repo: string, here: string): Promise<Repo> {
  const api = await createServerLorxClient();
  return must(await api.GET("/api/v1/repos/{owner}/{repo}", { params: repoPathParams(owner, repo) }), here);
}

/** Who wrote something imported from GitHub (HAL-1594): the views show an author by name. */
type Imported = { provider: string; login: string } | null | undefined;
const importedName = (i: Imported) => (i ? `${i.login} (${i.provider === "github" ? "GitHub" : i.provider})` : null);

/** Fills an empty author from where it was imported, so every view credits GitHub's authors. */
function credit<T extends { author?: string | null; imported?: Imported }>(x: T): T {
  return !x.author && x.imported ? { ...x, author: importedName(x.imported) } : x;
}

/** As `credit`, for timeline entries, whose author is their `actor`. */
function creditActor<T extends { actor?: string | null; imported?: Imported }>(x: T): T {
  return !x.actor && x.imported ? { ...x, actor: importedName(x.imported) } : x;
}

export type ListQuery = { state: ListState; author?: string; q?: string; sort: Sort; cursor?: string };

export async function loadList(owner: string, repo: string, query: ListQuery, here: string): Promise<{ repo: Repo; list: CrList }> {
  const api = await createServerLorxClient();
  const [r, l] = await Promise.all([
    api.GET("/api/v1/repos/{owner}/{repo}", { params: repoPathParams(owner, repo) }),
    api.GET("/api/v1/repos/{owner}/{repo}/crs", {
      params: {
        path: { owner, repo },
        query: {
          state: query.state,
          author: query.author || undefined,
          q: query.q || undefined,
          sort: query.sort,
          cursor: query.cursor || undefined,
          limit: 30,
        },
      },
    }),
  ]);
  const list = must(l, here);
  return { repo: must(r, here), list: { ...list, items: list.items.map(credit) } };
}

/** Open change requests in a repository (for the tab's count). */
async function openCount(api: Awaited<ReturnType<typeof createServerLorxClient>>, owner: string, repo: string): Promise<number | undefined> {
  const res = await api.GET("/api/v1/repos/{owner}/{repo}/crs", { params: { path: { owner, repo }, query: { state: "open", limit: 1 } } });
  return res.data ? Number(res.data.totals.open) : undefined;
}

export type FilesQuery = { revision?: number; since?: number };

export type DetailData = {
  repo: Repo;
  cr: CrDetail;
  files: { data: CrFiles; error?: undefined } | { data?: undefined; error: LoadError };
  commits: { data: CrCommits; error?: undefined } | { data?: undefined; error: LoadError };
  threads: { data: ThreadList; error?: undefined } | { data?: undefined; error: LoadError };
  reviews: Review[];
  branches: Ref[];
  openCount?: number;
};

export async function loadDetail(owner: string, repo: string, n: number, fq: FilesQuery, here: string): Promise<DetailData> {
  const api = await createServerLorxClient();
  const p = { path: { owner, repo, number: n } };
  const [r, cr, files, commits, threads, reviews, refs, count] = await Promise.all([
    api.GET("/api/v1/repos/{owner}/{repo}", { params: repoPathParams(owner, repo) }),
    api.GET("/api/v1/repos/{owner}/{repo}/crs/{number}", { params: p }),
    api.GET("/api/v1/repos/{owner}/{repo}/crs/{number}/files", {
      params: { ...p, query: { revision: fq.since ? undefined : fq.revision, since_revision: fq.since } },
    }),
    api.GET("/api/v1/repos/{owner}/{repo}/crs/{number}/commits", { params: p }),
    api.GET("/api/v1/repos/{owner}/{repo}/crs/{number}/comments", { params: p }),
    api.GET("/api/v1/repos/{owner}/{repo}/crs/{number}/reviews", { params: p }),
    api.GET("/api/v1/repos/{owner}/{repo}/refs", { params: { path: { owner, repo }, query: { kind: "branch" } } }),
    openCount(api, owner, repo),
  ]);
  const detail = must(cr, here);
  const conversation = either(threads);
  return {
    repo: must(r, here),
    cr: { ...credit(detail), timeline: detail.timeline.map(creditActor) },
    files: either(files),
    commits: either(commits),
    threads:
      "data" in conversation && conversation.data
        ? { data: { ...conversation.data, threads: conversation.data.threads.map((t) => ({ ...t, comments: t.comments.map(credit) })) } }
        : conversation,
    reviews: (reviews.data?.items ?? []).map(credit),
    branches: refs.data?.items ?? [],
    openCount: count,
  };
}

export async function loadConflicts(owner: string, repo: string, n: number, here: string) {
  const api = await createServerLorxClient();
  const p = { path: { owner, repo, number: n } };
  const [r, cr, conflicts, count] = await Promise.all([
    api.GET("/api/v1/repos/{owner}/{repo}", { params: repoPathParams(owner, repo) }),
    api.GET("/api/v1/repos/{owner}/{repo}/crs/{number}", { params: p }),
    api.GET("/api/v1/repos/{owner}/{repo}/crs/{number}/conflicts", { params: p }),
    openCount(api, owner, repo),
  ]);
  return { repo: must(r, here), cr: must(cr, here), conflicts: either<Conflicts>(conflicts), openCount: count };
}

export async function loadNew(owner: string, repo: string, base: string | undefined, head: string | undefined, here: string) {
  const api = await createServerLorxClient();
  const [r, refs, count] = await Promise.all([
    api.GET("/api/v1/repos/{owner}/{repo}", { params: repoPathParams(owner, repo) }),
    api.GET("/api/v1/repos/{owner}/{repo}/refs", { params: { path: { owner, repo }, query: { kind: "branch" } } }),
    openCount(api, owner, repo),
  ]);
  const theRepo = must(r, here);
  const branches = must(refs, here).items;
  const b = base || theRepo.default_branch;
  const h = head || branches.find((x) => !x.default && x.name !== b)?.name;
  let comparison: { data: Comparison; error?: undefined } | { data?: undefined; error: LoadError } | undefined;
  if (h && h !== b && branches.some((x) => x.name === h) && branches.some((x) => x.name === b)) {
    comparison = either(await api.GET("/api/v1/repos/{owner}/{repo}/compare", { params: { path: { owner, repo }, query: { base: b, head: h } } }));
  }
  return { repo: theRepo, branches, base: b, head: h, comparison, openCount: count };
}
