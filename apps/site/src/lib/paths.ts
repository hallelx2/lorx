// The app's URLs for accounts and repositories, in one place. Refs keep their slashes
// (`feature/login`), as the routes resolve the longest ref that exists; every other segment is
// encoded.

const seg = (s: string) => encodeURIComponent(s);
const refPath = (ref: string) => ref.split("/").map(seg).join("/");
const filePath = (path: string) => path.replace(/^\/+/, "").split("/").filter(Boolean).map(seg).join("/");

export const profilePath = (owner: string) => `/${seg(owner)}`;
export const newRepoPath = () => "/new";
export const repoPath = (owner: string, repo: string) => `/${seg(owner)}/${seg(repo)}`;
export const treePath = (owner: string, repo: string, ref: string, path?: string) =>
  `${repoPath(owner, repo)}/tree/${refPath(ref)}${path && filePath(path) ? `/${filePath(path)}` : ""}`;
export const blobPath = (owner: string, repo: string, ref: string, path: string) => `${repoPath(owner, repo)}/blob/${refPath(ref)}/${filePath(path)}`;
export const commitsPath = (owner: string, repo: string, ref: string) => `${repoPath(owner, repo)}/commits/${refPath(ref)}`;
export const commitPath = (owner: string, repo: string, sha: string) => `${repoPath(owner, repo)}/commit/${seg(sha)}`;
export const branchesPath = (owner: string, repo: string) => `${repoPath(owner, repo)}/branches`;
export const comparePath = (owner: string, repo: string, base: string, head: string) => `${repoPath(owner, repo)}/compare/${refPath(base)}...${refPath(head)}`;
export const crsPath = (owner: string, repo: string) => `${repoPath(owner, repo)}/crs`;
export const repoRulesPath = (owner: string, repo: string) => `${repoPath(owner, repo)}/settings/rules`;
export const repoRunnersPath = (owner: string, repo: string) => `${repoPath(owner, repo)}/settings/runners`;
export const repoSecretsPath = (owner: string, repo: string) => `${repoPath(owner, repo)}/settings/secrets`;
/** Where GitHub repositories are connected, and the server route that sends the browser to GitHub. */
const withInto = (path: string, into?: string) => (into ? `${path}?into=${encodeURIComponent(into)}` : path);
/** `into` is a Lorx repository of yours to connect, instead of making a new one. */
export const connectGithubPath = (into?: string) => withInto("/settings/integrations/github", into);
export const githubInstallPath = (into?: string) => withInto("/api/v1/github/connect/start", into);
export const repoGithubPath = (owner: string, repo: string) => `${repoPath(owner, repo)}/settings/github`;
export const repoAccessPath = (owner: string, repo: string) => `${repoPath(owner, repo)}/settings/access`;
export const crPath = (owner: string, repo: string, n: number | string) => `${repoPath(owner, repo)}/cr/${seg(String(n))}`;
export const actionsPath = (owner: string, repo: string) => `${repoPath(owner, repo)}/actions`;
export const runPath = (owner: string, repo: string, n: number | string, job?: string) =>
  `${actionsPath(owner, repo)}/runs/${seg(String(n))}${job ? `?job=${seg(job)}` : ""}`;
/** The review rules a repository's reviews run (HAL-2270). */
export const reviewRulesPath = (owner: string, repo: string) => `${repoPath(owner, repo)}/review/rules`;
export const workflowsPath = (owner: string, repo: string) => `${actionsPath(owner, repo)}/workflows`;
