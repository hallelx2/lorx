// /dashboard: the signed-in account's home. ?mine=1 narrows runs to the ones they started.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { gitOrigin } from "@/module/app/server/git-origin";
import { loadHome } from "@/module/app/server/home";
import { homeMeta, HomeView } from "@/module/app/views/HomeView";

export const metadata: Metadata = homeMeta;

export default async function Page({ searchParams }: { searchParams: Promise<{ mine?: string }> }) {
  const me = await requireSession("/dashboard");
  const [{ mine }, data] = await Promise.all([searchParams, loadHome(me.username)]);
  return <HomeView username={me.username} data={data} mine={mine === "1"} gitOrigin={gitOrigin()} now={Date.now()} />;
}
