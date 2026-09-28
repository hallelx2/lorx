// Loads runners for the live Runners pages: an account's (/settings/runners) and a repository's
// (/{owner}/{repo}/settings/runners). A failure is shown in the page, not thrown.
import "server-only";
import { createServerLorxClient } from "@/lib/api.server";
import type { Loaded, Runner } from "../components/runners/RunnersPanel";
import { settle, unreachable } from "./account";

export async function loadAccountRunners(): Promise<Loaded<Runner[]>> {
  const client = await createServerLorxClient();
  return client.GET("/api/v1/user/runners").then((r) => settle(r, (d) => d.items), unreachable<Runner[]>);
}

export async function loadRepoRunners(owner: string, repo: string): Promise<Loaded<Runner[]>> {
  const client = await createServerLorxClient();
  return client
    .GET("/api/v1/repos/{owner}/{repo}/runners", { params: { path: { owner, repo } } })
    .then((r) => settle(r, (d) => d.items), unreachable<Runner[]>);
}
