// /dashboard/repositories: every repository of the signed-in account, newest activity first.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { loadCards } from "@/module/app/server/repo-cards";
import { RepositoriesView } from "@/module/app/views/RepositoriesView";

export const metadata: Metadata = { title: "Repositories · Lorx" };

export default async function Page() {
  const me = await requireSession("/dashboard/repositories");
  return <RepositoriesView cards={await loadCards(me.username)} now={Date.now()} />;
}
