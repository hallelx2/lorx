// The dashboard, on lorx-server's data: the signed-in account's repositories, each with its
// latest push, the most recent pushes across them, the repositories most recently committed to
// and the account's activity. Hand-written (convert.mjs leaves a
// page.tsx without its GENERATED banner alone).
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { gitOrigin } from "@/module/app/server/git-origin";
import { listAccountRepos, withPushes } from "@/module/app/server/repos";
import { getActivity, getContributions } from "@/module/app/server/activity";
import { LiveDashboardView, liveDashboardMeta } from "@/module/app/views/LiveDashboardView";

export const metadata: Metadata = liveDashboardMeta;

export default async function Page() {
  const me = await requireSession("/dashboard");
  const [listed, contributions, activity] = await Promise.all([
    listAccountRepos(me.username),
    getContributions(me.username),
    getActivity(me.username, 20),
  ]);
  if (!listed) throw new Error(`GET /users/${me.username}/repos answered 404 for the signed-in account`);
  const { repos, pushes } = await withPushes(listed, 15);
  return (
    <LiveDashboardView
      username={me.username}
      repos={repos}
      pushes={pushes}
      contributions={contributions}
      activity={activity}
      gitOrigin={gitOrigin()}
      now={Date.now()}
    />
  );
}
