// Wired to the API (see src/lib/data-source.ts), so no longer generated: scripts/convert.mjs
// leaves a route file alone once it stops starting with its GENERATED banner.
//
// /actions: the latest run in each of the signed-in account's repositories (HAL-1727). The
// design's flat page showed one made-up repository; runs live per repository, at
// /{owner}/{repo}/actions.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { listAccountRepos } from "@/module/app/server/repos";
import { latestRuns } from "@/module/actions/data.server";
import { ActionsHomeView } from "@/module/actions/views/ActionsHomeView";

export const metadata: Metadata = { title: "Actions · Lorx" };

export default async function Page() {
  const me = await requireSession("/actions");
  const repos = (await listAccountRepos(me.username)) ?? [];
  return <ActionsHomeView repos={await latestRuns(repos)} now={Date.now()} />;
}
