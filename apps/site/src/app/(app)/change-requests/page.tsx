// /change-requests?state=&mine=1: change requests across the signed-in account's repositories.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { accountRuns } from "@/module/actions/data.server";
import { accountCrs } from "@/module/app/server/change-requests";
import { accountRepos } from "@/module/app/server/nav";
import { AccountCrsView, type AccountCrState } from "@/module/cr/views/AccountCrsView";

export const metadata: Metadata = { title: "Change requests · Lorx" };

export default async function Page({ searchParams }: { searchParams: Promise<{ state?: string; mine?: string }> }) {
  const me = await requireSession("/change-requests");
  const sp = await searchParams;
  const state: AccountCrState = sp.state === "merged" || sp.state === "closed" ? sp.state : "open";
  const repos = await accountRepos(me.username);
  const [data, runs] = await Promise.all([accountCrs(repos, state), accountRuns(repos)]);
  return <AccountCrsView data={data} runs={runs} repos={repos.length} state={state} mine={sp.mine === "1"} me={me.username} />;
}
