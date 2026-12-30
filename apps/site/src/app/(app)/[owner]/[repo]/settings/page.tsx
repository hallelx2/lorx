// /{owner}/{repo}/settings: opens on the branch rules, the page every reader may see.
import { redirect } from "next/navigation";
import { repoRulesPath } from "@/lib/paths";

export default async function Page({ params }: { params: Promise<{ owner: string; repo: string }> }) {
  const { owner, repo } = await params;
  redirect(repoRulesPath(decodeURIComponent(owner), decodeURIComponent(repo)));
}
