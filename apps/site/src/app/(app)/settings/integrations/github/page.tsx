// /settings/integrations/github: install the GitHub App, then run a repository on Lorx.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { loadGithubConnect } from "@/module/app/server/github";
import { GithubConnectView } from "@/module/app/views/GithubConnectView";

export const metadata: Metadata = { title: "Connect GitHub · Lorx", description: "" };

export default async function Page({ searchParams }: { searchParams: Promise<Record<string, string | string[] | undefined>> }) {
  const me = await requireSession("/settings/integrations/github");
  const q = await searchParams;
  const one = (k: string) => (typeof q[k] === "string" ? q[k] : undefined);
  const data = await loadGithubConnect(Number(one("installation")) || undefined, Math.max(1, Math.floor(Number(one("page"))) || 1));
  return <GithubConnectView data={data} me={me} error={one("error")} requested={one("requested") === "1"} checking={one("checking") === "1"} into={one("into") || undefined} />;
}
