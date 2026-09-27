// What each repository page loads, so every page.tsx stays a gate and a loader call. Each
// returns plain props for its view, or tells the page to redirect or show the empty state.
import "server-only";
import {
  blobPath,
  commitsPath,
  comparePath,
  repoPath,
  treePath,
} from "@/lib/paths";
import {
  getBlame,
  getBlob,
  getCommit,
  getCommits,
  getCompare,
  getRefs,
  getRepo,
  getCommunity,
  getStats,
  getTree,
  safeDecode,
  splitRefPath,
  type Repo,
  kindAt,
} from "./data.server";
import { highlightLines, languageFor } from "./highlight.server";
import { renderMarkdown } from "./markdown.server";
import { refLabel, refMenu } from "./menu.server";
import type { TreeViewProps } from "./views/TreeView";
import type { BlobMode, BlobViewProps } from "./views/BlobView";
import type { CommitsViewProps } from "./views/CommitsView";
import type { CompareViewProps } from "./views/CompareView";

export type Loaded<P> =
  | { kind: "view"; props: P }
  | { kind: "empty"; repo: Repo }
  | { kind: "redirect"; to: string }
  // Nothing at that path: the page answers 404.
  | { kind: "missing" };

/**
 * The route's owner and repo, decoded. Repository pages are open to signed-out visitors: the
 * API answers what the viewer may see (a public repository to anyone, a private one to its
 * members), and a 404 otherwise, which the page shows as not found. `path` and `search` are
 * where a visitor who chooses to sign in comes back to.
 */
export async function gate(
  params: Promise<{ owner: string; repo: string }>,
  // eslint-disable-next-line @typescript-eslint/no-unused-vars
  _path: (owner: string, repo: string) => string = repoPath,
  // eslint-disable-next-line @typescript-eslint/no-unused-vars
  _search?: Record<string, string | string[] | undefined>,
): Promise<{ owner: string; repo: string }> {
  const p = await params;
  return { owner: safeDecode(p.owner), repo: safeDecode(p.repo) };
}

const MARKDOWN = /\.(md|markdown|mdown|mkd|mdx)$/i;

/** A README (or any markdown file) as safe HTML; a plain-text README as preformatted text. */
function readmeHtml(
  text: string,
  owner: string,
  repo: string,
  ref: string,
  path: string,
): string {
  if (MARKDOWN.test(path))
    return renderMarkdown(text, { owner, repo, ref, path });
  const esc = text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
  return `<pre style="white-space:pre-wrap">${esc}</pre>`;
}

/** The home page (ref undefined, path "") or a directory. */
export async function loadTree(
  owner: string,
  repo: string,
  ref: string | undefined,
  path: string,
  home: boolean,
): Promise<Loaded<TreeViewProps>> {
  const r = await getRepo(owner, repo);
  if (r.empty) return { kind: "empty", repo: r };
  const gitRef = ref ?? r.default_branch;
  const [tree, stats, community] = await Promise.all([
    getTree(owner, repo, gitRef, path, !home),
    !path ? getStats(owner, repo, gitRef) : Promise.resolve(null),
    home ? getCommunity(owner, repo, gitRef) : Promise.resolve(null),
  ]);
  if (tree === "empty") return { kind: "empty", repo: r };
  if (tree === null) {
    // A file (show it) or nothing at all (404), never a redirect back and forth.
    const kind = await kindAt(owner, repo, gitRef, path);
    return kind && kind !== "dir"
      ? { kind: "redirect", to: blobPath(owner, repo, gitRef, path) }
      : { kind: "missing" };
  }
  const [menu, last] = await Promise.all([
    refMenu(owner, repo, refLabel(gitRef), (x) =>
      home ? treePath(owner, repo, x) : treePath(owner, repo, x, path),
    ),
    path
      ? getCommits(owner, repo, { ref: tree.commit.sha, path, limit: 1 })
      : Promise.resolve(null),
  ]);
  const lastCommit =
    last && last !== "empty" && last.items[0] ? last.items[0] : tree.commit;
  const isDefault = gitRef === r.default_branch;
  const branches = await getRefs(owner, repo, "branch");
  const isBranch = branches.some((b) => b.name === gitRef);
  return {
    kind: "view",
    props: {
      repo: r,
      gitRef,
      path,
      tree,
      lastCommit,
      stats,
      community,
      menu,
      readmeHtml:
        tree.readme?.text != null
          ? readmeHtml(tree.readme.text, owner, repo, gitRef, tree.readme.path)
          : undefined,
      compareHref:
        isBranch && !isDefault
          ? comparePath(owner, repo, r.default_branch, gitRef)
          : `${repoPath(owner, repo)}/compare`,
      home,
      isBranch,
    },
  };
}

/** /tree/{ref}/{path} */
export async function loadTreeAt(
  owner: string,
  repo: string,
  segments: string[],
): Promise<Loaded<TreeViewProps>> {
  const r = await getRepo(owner, repo);
  if (r.empty) return { kind: "redirect", to: repoPath(owner, repo) };
  const { ref, path } = await splitRefPath(owner, repo, segments);
  return loadTree(owner, repo, ref, path, false);
}

/** /blob/{ref}/{path}, as code, blame, or (markdown) a preview. */
export async function loadBlob(
  owner: string,
  repo: string,
  segments: string[],
  view: string | undefined,
): Promise<Loaded<BlobViewProps>> {
  const r = await getRepo(owner, repo);
  if (r.empty) return { kind: "redirect", to: repoPath(owner, repo) };
  const { ref, path } = await splitRefPath(owner, repo, segments);
  if (!path) return { kind: "redirect", to: treePath(owner, repo, ref) };
  const blob = await getBlob(owner, repo, ref, path, true);
  if (!blob)
    return (await kindAt(owner, repo, ref, path)) === "dir"
      ? { kind: "redirect", to: treePath(owner, repo, ref, path) }
      : { kind: "missing" };
  const isMarkdown = MARKDOWN.test(path);
  const mode: BlobMode =
    view === "blame"
      ? "blame"
      : view === "code"
        ? "code"
        : view === "preview" && isMarkdown
          ? "preview"
          : isMarkdown
            ? "preview"
            : "code";
  const showable = !blob.binary && !blob.truncated && blob.text != null;
  // A file ending in a newline has no line after it.
  const text = showable
    ? blob.text!.endsWith("\n")
      ? blob.text!.slice(0, -1)
      : blob.text!
    : "";
  const [menu, last, blame] = await Promise.all([
    refMenu(owner, repo, refLabel(ref), (x) => blobPath(owner, repo, x, path)),
    getCommits(owner, repo, { ref: blob.commit.sha, path, limit: 1 }),
    mode === "blame" && showable
      ? getBlame(owner, repo, blob.commit.sha, path)
      : Promise.resolve(null),
  ]);
  const raw = `/api/v1/repos/${encodeURIComponent(owner)}/${encodeURIComponent(repo)}/raw?ref=${blob.commit.sha}&path=${encodeURIComponent(path)}`;
  return {
    kind: "view",
    props: {
      repo: r,
      gitRef: ref,
      path,
      blob,
      lastCommit: last !== "empty" ? (last.items[0] ?? null) : null,
      menu,
      mode,
      lines: showable
        ? highlightLines(text, languageFor(path, blob.language))
        : null,
      previewHtml:
        isMarkdown && showable
          ? renderMarkdown(blob.text!, { owner, repo, ref, path })
          : undefined,
      blame:
        blame === null
          ? null
          : blame instanceof Error
            ? {
                status: blame.status,
                message: blame.message.replace(/^.*?: /, ""),
              }
            : blame,
      rawHref: raw,
      language: blob.language,
    },
  };
}

/** /commits/{ref}?path=&cursor= */
export async function loadCommits(
  owner: string,
  repo: string,
  segments: string[] | undefined,
  q: { path?: string; cursor?: string },
): Promise<Loaded<CommitsViewProps>> {
  const r = await getRepo(owner, repo);
  if (r.empty) return { kind: "redirect", to: repoPath(owner, repo) };
  const ref = segments?.length
    ? segments.map(safeDecode).join("/")
    : r.default_branch;
  const path = q.path ?? "";
  const [list, menu] = await Promise.all([
    getCommits(owner, repo, { ref, path, cursor: q.cursor, limit: 40 }),
    refMenu(
      owner,
      repo,
      refLabel(ref),
      (x) =>
        commitsPath(owner, repo, x) +
        (path ? `?path=${encodeURIComponent(path)}` : ""),
    ),
  ]);
  if (list === "empty") return { kind: "redirect", to: repoPath(owner, repo) };
  const params = new URLSearchParams();
  if (path) params.set("path", path);
  if (list.next_cursor) params.set("cursor", list.next_cursor);
  return {
    kind: "view",
    props: {
      repo: r,
      gitRef: ref,
      path,
      commits: list.items,
      menu,
      olderHref: list.next_cursor
        ? `${commitsPath(owner, repo, ref)}?${params}`
        : null,
      paged: !!q.cursor,
    },
  };
}

/** /commit/{sha}?file= : the commit, with one file's whole diff when asked for. */
export async function loadCommit(
  owner: string,
  repo: string,
  sha: string,
  file?: string,
) {
  const [r, detail] = await Promise.all([
    getRepo(owner, repo),
    getCommit(owner, repo, sha),
  ]);
  if (file) {
    const one = await getCommit(owner, repo, sha, file);
    const full = one.files.find((f) => f.path === file);
    if (full)
      detail.files = detail.files.map((f) => (f.path === file ? full : f));
  }
  return { repo: r, detail };
}

/** /branches?kind=tag&q= */
export async function loadBranches(
  owner: string,
  repo: string,
  kind: "branch" | "tag",
  q: string,
) {
  const [r, branches, tags] = await Promise.all([
    getRepo(owner, repo),
    getRefs(owner, repo, "branch"),
    getRefs(owner, repo, "tag"),
  ]);
  const needle = q.trim().toLowerCase();
  const refs = (kind === "branch" ? branches : tags).filter(
    (x) => !needle || x.name.toLowerCase().includes(needle),
  );
  return {
    repo: r,
    kind,
    refs,
    q,
    branchCount: branches.length,
    tagCount: tags.length,
  };
}

/** /compare/{base}...{head}?file= ; /compare alone picks the default branch as the base. */
export async function loadCompare(
  owner: string,
  repo: string,
  segments: string[] | undefined,
  file?: string,
): Promise<Loaded<CompareViewProps>> {
  const r = await getRepo(owner, repo);
  if (r.empty) return { kind: "redirect", to: repoPath(owner, repo) };
  const spec = (segments ?? []).map(safeDecode).join("/");
  let base = r.default_branch,
    head = "";
  if (spec.includes("...")) [base, head] = spec.split("...", 2);
  else if (spec.includes(".."))
    return {
      kind: "redirect",
      to: comparePath(owner, repo, spec.split("..")[0], spec.split("..")[1]),
    };
  else if (spec) head = spec;
  if (!base) base = r.default_branch;
  const [branches, tags] = await Promise.all([
    getRefs(owner, repo, "branch"),
    getRefs(owner, repo, "tag"),
  ]);
  let cmp =
    head && head !== base ? await getCompare(owner, repo, base, head) : null;
  if (cmp && file) {
    const one = await getCompare(owner, repo, base, head, file);
    const full = one.files.find((f) => f.path === file);
    if (full)
      cmp = {
        ...cmp,
        files: cmp.files.map((f) => (f.path === file ? full : f)),
      };
  }
  const isBranch = (x: string) => branches.some((b) => b.name === x);
  return {
    kind: "view",
    props: {
      repo: r,
      base,
      head,
      cmp,
      refs: {
        branches: branches.map((b) => b.name),
        tags: tags.map((t) => t.name),
      },
      canOpen:
        isBranch(base) && isBranch(head) && r.viewer.can.includes("read"),
      filesFirst: !!file,
    },
  };
}
