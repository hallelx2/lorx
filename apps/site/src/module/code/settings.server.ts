// What a repository's Secrets and GitHub link pages read. A failure is shown in the page.
import "server-only";
import type { components } from "@lorx/api";
import { createServerLorxClient } from "@/lib/api.server";
import { settle, unreachable, type Loaded } from "@/module/app/server/account";

type S = components["schemas"];
export type Secrets = S["SecretsOut"];
export type GithubLink = S["GithubLinkOut"];

export async function loadSecrets(owner: string, repo: string): Promise<Loaded<Secrets>> {
  const client = await createServerLorxClient();
  return client.GET("/api/v1/repos/{owner}/{repo}/secrets", { params: { path: { owner, repo } } }).then((r) => settle(r, (d) => d), unreachable<Secrets>);
}

/** The account's own secrets that reach this repository: they arrive in its jobs too. */
export async function loadReachingSecrets(fullName: string): Promise<Loaded<S["SecretOut"][]>> {
  const client = await createServerLorxClient();
  return client.GET("/api/v1/user/secrets").then((r) => settle(r, (d) => d.items.filter((s) => s.repositories?.includes(fullName))), unreachable<S["SecretOut"][]>);
}

/** The linked GitHub repository, or null when there is none (the API's 404). */
export async function loadGithubLink(owner: string, repo: string): Promise<Loaded<GithubLink | null>> {
  const client = await createServerLorxClient();
  return client
    .GET("/api/v1/repos/{owner}/{repo}/github", { params: { path: { owner, repo } } })
    .then((r) => (r.response.status === 404 ? { ok: true as const, data: null } : settle(r, (d) => d as GithubLink | null)), unreachable<GithubLink | null>);
}
