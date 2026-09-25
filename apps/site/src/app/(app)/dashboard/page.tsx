// The dashboard, on lorx-server's data: the signed-in account's repositories, each with its
// latest push, and the most recent pushes across them. Hand-written (convert.mjs leaves a
// page.tsx without its GENERATED banner alone).
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { gitOrigin } from "@/module/app/server/git-origin";
import { listAccountRepos, withPushes } from "@/module/app/server/repos";
import { LiveDashboardView, liveDashboardMeta } from "@/module/app/views/LiveDashboardView";

export const metadata: Metadata = liveDashboardMeta;

export default async function Page() {
  const me = await requireSession("/dashboard");
  const listed = await listAccountRepos(me.username);
  if (!listed) throw new Error(`GET /users/${me.username}/repos answered 404 for the signed-in account`);
  const { repos, pushes } = await withPushes(listed, 15);
  return <LiveDashboardView username={me.username} repos={repos} pushes={pushes} gitOrigin={gitOrigin()} now={Date.now()} />;
}
