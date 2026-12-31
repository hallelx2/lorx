// Reads for the repository pages, on the server, with the visitor's session. Each page calls
// these from page.tsx and hands the view plain data. What the API says maps onto the app:
//   404 (no such repository, one you cannot see, a ref or path that is not there) -> the app's 404
//   409 empty_repository -> the empty-repository state
//   anything else unexpected -> the error boundary (the design's 500 screen)
import "server-only";
import { cache } from "react";
import { notFound } from "next/navigation";
import type { components } from "@lorx/api";
import { createServerLorxClient } from "@/lib/api.server";

type S = components["schemas"];
export type Repo = S["RepoOut"];
export type Tree = S["TreeOut"];
export type TreeEntry = S["TreeEntry"];
export type Commit = S["CommitOut"];
export type Blob = S["BlobResponse"];
export type Blame = S["BlameOut"];
export type CommitList = S["CommitList"];
export type CommitDetail = S["CommitDetail"];
export type Comparison = S["Comparison"];
export type DiffFile = S["DiffFile"];
export type Ref = S["RefOut"];
export type Stats = S["RepoStats"];
export type Community = S["Community"];
export type BranchRule = S["BranchRuleOut"];

/** An API answer the page has to treat as something other than data. */
export class ApiAnswer extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

type Res<T> = { data?: T; error?: unknown; response: Response };

/** The data, or: 404 -> notFound(); any other failure -> ApiAnswer (thrown). */
function take<T>(what: string, res: Res<T>, { allow404 = false } = {}): T {
  if (res.response.ok && res.data !== undefined) return res.data;
  const body = (res.error ?? {}) as {
    error?: { code?: string; message?: string };
  };
  const code = body.error?.code ?? "unknown";
  if (res.response.status === 404 && !allow404) notFound();
  throw new ApiAnswer(
    res.response.status,
    code,
    `${what} answered ${res.response.status} ${code}: ${body.error?.message ?? ""}`,
  );
}

const client = cache(() => createServerLorxClient());

type P = { owner: string; repo: string };
const pp = (o: string, r: string) => ({ path: { owner: o, repo: r } as P });

export const getRepo = cache(
  async (owner: string, repo: string): Promise<Repo> => {
    const c = await client();
    return take(
      "GET /repos/{owner}/{repo}",
      await c.GET("/api/v1/repos/{owner}/{repo}", { params: pp(owner, repo) }),
    );
  },
);

/** The repository's branch rules; anyone who can read its code may see them. */
export const getRules = cache(async (owner: string, repo: string): Promise<BranchRule[]> => {
  const c = await client();
  return take("GET rules", await c.GET("/api/v1/repos/{owner}/{repo}/rules", { params: pp(owner, repo) })).items;
});

const pathMissing = (res: Res<unknown>) =>
  res.response.status === 404 &&
  (res.error as { error?: { code?: string } } | undefined)?.error?.code ===
    "path_not_found";

/**
 * The tree at `ref`/`path`; "empty" for a repository nothing has been pushed to; null when
 * `soft` and nothing is at that path as a directory (it may be a file: the page redirects).
 */
export async function getTree(
  owner: string,
  repo: string,
  ref: string | undefined,
  path: string,
  soft = false,
): Promise<Tree | "empty" | null> {
  const c = await client();
  const res = await c.GET("/api/v1/repos/{owner}/{repo}/tree", {
    params: { ...pp(owner, repo), query: { ref, path: path || undefined } },
  });
  if (res.response.status === 409) return "empty";
  if (soft && pathMissing(res)) return null;
  return take("GET tree", res);
}

/**
 * What is at `ref`/`path`, read from its parent directory: `dir`, `file`, `symlink`, `submodule`,
 * or null when nothing is. The API answers the same 404 for "nothing here" and "not that kind of
 * thing" on /tree and /blob, so this tells a file from a missing path before redirecting.
 */
export async function kindAt(
  owner: string,
  repo: string,
  ref: string,
  path: string,
): Promise<string | null> {
  const clean = path.replace(/^\/+|\/+$/g, "");
  if (!clean) return "dir";
  const slash = clean.lastIndexOf("/");
  const parent = slash < 0 ? "" : clean.slice(0, slash);
  const name = clean.slice(slash + 1);
  const listing = await getTree(owner, repo, ref, parent, true);
  if (!listing || listing === "empty") return null;
  return listing.entries.find((e) => e.name === name)?.kind ?? null;
}

/** The file at `ref`/`path`; null when `soft` and it is not a file (it may be a directory). */
export async function getBlob(
  owner: string,
  repo: string,
  ref: string,
  path: string,
  soft = false,
): Promise<Blob | null> {
  const c = await client();
  const res = await c.GET("/api/v1/repos/{owner}/{repo}/blob", {
    params: { ...pp(owner, repo), query: { ref, path } },
  });
  if (soft && pathMissing(res)) return null;
  return take("GET blob", res);
}

/** Blame, or the API's refusal (413 file_too_large) as an ApiAnswer the view explains. */
export async function getBlame(
  owner: string,
  repo: string,
  ref: string,
  path: string,
): Promise<Blame | ApiAnswer> {
  const c = await client();
  try {
    return take(
      "GET blame",
      await c.GET("/api/v1/repos/{owner}/{repo}/blame", {
        params: { ...pp(owner, repo), query: { ref, path } },
      }),
    );
  } catch (e) {
    if (e instanceof ApiAnswer && e.status !== 500) return e;
    throw e;
  }
}

export async function getCommits(
  owner: string,
  repo: string,
  q: { ref?: string; path?: string; cursor?: string; limit?: number },
): Promise<CommitList | "empty"> {
  const c = await client();
  const res = await c.GET("/api/v1/repos/{owner}/{repo}/commits", {
    params: {
      ...pp(owner, repo),
      query: {
        ref: q.ref,
        path: q.path || undefined,
        cursor: q.cursor || undefined,
        limit: q.limit,
      },
    },
  });
  if (res.response.status === 409) return "empty";
  return take("GET commits", res);
}

export async function getCommit(
  owner: string,
  repo: string,
  sha: string,
  file?: string,
): Promise<CommitDetail> {
  const c = await client();
  return take(
    "GET commit",
    await c.GET("/api/v1/repos/{owner}/{repo}/commits/{sha}", {
      params: {
        path: { owner, repo, sha },
        query: { file: file || undefined },
      },
    }),
  );
}

export async function getCompare(
  owner: string,
  repo: string,
  base: string,
  head: string,
  file?: string,
): Promise<Comparison> {
  const c = await client();
  return take(
    "GET compare",
    await c.GET("/api/v1/repos/{owner}/{repo}/compare", {
      params: {
        ...pp(owner, repo),
        query: { base, head, file: file || undefined },
      },
    }),
  );
}

export const getRefs = cache(
  async (
    owner: string,
    repo: string,
    kind: "branch" | "tag",
    q?: string,
  ): Promise<Ref[]> => {
    const c = await client();
    return take(
      "GET refs",
      await c.GET("/api/v1/repos/{owner}/{repo}/refs", {
        params: { ...pp(owner, repo), query: { kind, q: q || undefined } },
      }),
    ).items;
  },
);

/** The branches, with how far each is from the default one. */
export async function getBranches(owner: string, repo: string): Promise<Ref[]> {
  const c = await client();
  return take(
    "GET refs",
    await c.GET("/api/v1/repos/{owner}/{repo}/refs", {
      params: { ...pp(owner, repo), query: { kind: "branch", divergence: true } },
    }),
  ).items;
}

/** How many change requests are open, for the repository's tabs; undefined when it can't be read. */
export const openCrCount = cache(async (owner: string, repo: string): Promise<number | undefined> => {
  const c = await client();
  const res = await c
    .GET("/api/v1/repos/{owner}/{repo}/crs", { params: { ...pp(owner, repo), query: { state: "open", limit: 1 } } })
    .catch(() => null);
  return res?.data ? Number(res.data.totals.open) : undefined;
});

/** Stats for a ref, or null when there is nothing to count yet. */
export async function getStats(
  owner: string,
  repo: string,
  ref?: string,
): Promise<Stats | null> {
  const c = await client();
  const res = await c.GET("/api/v1/repos/{owner}/{repo}/stats", {
    params: { ...pp(owner, repo), query: { ref } },
  });
  if (res.response.status === 409) return null;
  return take("GET stats", res);
}

/** The README, licence and other community files at a ref, or null when there are no commits. */
export async function getCommunity(
  owner: string,
  repo: string,
  ref?: string,
): Promise<Community | null> {
  const c = await client();
  const res = await c.GET("/api/v1/repos/{owner}/{repo}/community", {
    params: { ...pp(owner, repo), query: { ref } },
  });
  if (res.response.status === 409) return null;
  // Secondary to the page: an API without this endpoint (an older server) or a failed read
  // leaves the About panel without its community links rather than failing the whole page.
  if (!res.response.ok) {
    console.warn(`GET community for ${owner}/${repo}: ${res.response.status}`);
    return null;
  }
  return take("GET community", res);
}

/**
 * Splits `/tree/<ref...>/<path...>` segments into the ref and the path. A ref may contain
 * slashes (`feature/login`), so the longest branch or tag name that the segments start with
 * wins, as GitHub does; otherwise the first segment is the ref (a sha, or a name the API will
 * answer 404 for).
 */
export async function splitRefPath(
  owner: string,
  repo: string,
  segments: string[],
): Promise<{ ref: string; path: string }> {
  const parts = segments.map((s) => safeDecode(s));
  if (parts.length <= 1) return { ref: parts[0] ?? "", path: "" };
  const [branches, tags] = await Promise.all([
    getRefs(owner, repo, "branch"),
    getRefs(owner, repo, "tag"),
  ]);
  const joined = parts.join("/");
  let best = "";
  for (const r of [...branches, ...tags]) {
    if (
      (joined === r.name || joined.startsWith(`${r.name}/`)) &&
      r.name.length > best.length
    )
      best = r.name;
  }
  const ref = best || parts[0];
  return { ref, path: joined.slice(ref.length).replace(/^\/+/, "") };
}

/** Next hands params over still percent-encoded in some cases; decoding twice is harmless for real names. */
export function safeDecode(s: string): string {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}
