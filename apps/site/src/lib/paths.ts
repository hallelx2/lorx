// URLs of the app's repository pages, in one place. A ref may contain slashes
// (`feature/login`) and is kept as path segments; every other segment is encoded.

const seg = (s: string) => encodeURIComponent(s);
/** A `/`-separated value (a ref or a path in the tree), each segment encoded. */
const segs = (s: string) =>
  s
    .split("/")
    .filter((x) => x !== "")
    .map(seg)
    .join("/");

/** /{owner}/{repo}: the repository's home. */
export function repoPath(owner: string, repo: string): string {
  return `/${seg(owner)}/${seg(repo)}`;
}

/** /{owner}/{repo}/tree/{ref}/{path}: a directory at a ref (the root when `path` is empty). */
export function treePath(owner: string, repo: string, ref: string, path?: string): string {
  const p = path ? segs(path) : "";
  return `${repoPath(owner, repo)}/tree/${segs(ref)}${p ? `/${p}` : ""}`;
}

/** /{owner}/{repo}/blob/{ref}/{path}: a file at a ref. */
export function blobPath(owner: string, repo: string, ref: string, path: string): string {
  return `${repoPath(owner, repo)}/blob/${segs(ref)}/${segs(path)}`;
}

/** /{owner}/{repo}/commits/{ref}: the history of a ref. */
export function commitsPath(owner: string, repo: string, ref: string): string {
  return `${repoPath(owner, repo)}/commits/${segs(ref)}`;
}

/** /{owner}/{repo}/commit/{sha}: one commit and its diff. */
export function commitPath(owner: string, repo: string, sha: string): string {
  return `${repoPath(owner, repo)}/commit/${seg(sha)}`;
}

/** /{owner}/{repo}/branches */
export function branchesPath(owner: string, repo: string): string {
  return `${repoPath(owner, repo)}/branches`;
}

/** /{owner}/{repo}/compare/{base}...{head}: three-dot, as a change request compares. */
export function comparePath(owner: string, repo: string, base: string, head: string): string {
  return `${repoPath(owner, repo)}/compare/${segs(base)}...${segs(head)}`;
}

/** /{owner}/{repo}/crs: the repository's change requests. */
export function crsPath(owner: string, repo: string): string {
  return `${repoPath(owner, repo)}/crs`;
}

/** /{owner}/{repo}/crs/{n}: one change request. */
export function crPath(owner: string, repo: string, n: number | string): string {
  return `${crsPath(owner, repo)}/${seg(String(n))}`;
}

/** /{owner}: an account's profile. */
export function profilePath(owner: string): string {
  return `/${seg(owner)}`;
}

/** /new: create a repository. */
export function newRepoPath(): string {
  return "/new";
}
