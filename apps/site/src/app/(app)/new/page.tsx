// /new: create a repository (POST /api/v1/repos from the form's wired behaviour).
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { gitOrigin } from "@/module/app/server/git-origin";
import { NewRepoView, newRepoMeta } from "@/module/app/views/NewRepoView";

export const metadata: Metadata = newRepoMeta;

export default async function Page() {
  const me = await requireSession("/new");
  return <NewRepoView username={me.username} gitOrigin={gitOrigin()} />;
}
