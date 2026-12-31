// What /settings/integrations/github shows: where the GitHub App is installed for this person, and
// one page of the repositories they administer there.
import "server-only";
import type { components } from "@lorx/api";
import { createServerLorxClient } from "@/lib/api.server";
import { type Loaded, settle, unreachable } from "./account";

type S = components["schemas"];
export type Installation = S["GithubInstallationOut"];
export type GithubRepos = S["GithubRepoList"];
export type GithubConnect =
  | { on: false }
  | {
      on: true;
      signIn: { github: boolean; google: boolean };
      installations: Loaded<S["GithubInstallations"]>;
      chosen: Installation | null;
      page: number;
      repos: Loaded<GithubRepos> | null;
    };

export async function loadGithubConnect(installation: number | undefined, page: number): Promise<GithubConnect> {
  const client = await createServerLorxClient();
  const [providers, installations] = await Promise.all([
    client.GET("/api/v1/auth/providers").then((r) => settle(r, (d) => d), unreachable<S["Providers"]>),
    client.GET("/api/v1/github/installations").then((r) => settle(r, (d) => d), unreachable<S["GithubInstallations"]>),
  ]);
  if (providers.ok && !providers.data.github_app) return { on: false };
  const items = installations.ok ? installations.data.items : [];
  const chosen = items.find((i) => i.installation_id === installation) ?? items.find((i) => !i.suspended) ?? items[0] ?? null;
  const repos =
    chosen && !chosen.suspended
      ? await client
          .GET("/api/v1/github/installations/{installation_id}/repos", { params: { path: { installation_id: chosen.installation_id }, query: { page } } })
          .then((r) => settle(r, (d) => d), unreachable<GithubRepos>)
      : null;
  return { on: true, signIn: { github: providers.ok && providers.data.github, google: providers.ok && providers.data.google }, installations, chosen, page, repos };
}
