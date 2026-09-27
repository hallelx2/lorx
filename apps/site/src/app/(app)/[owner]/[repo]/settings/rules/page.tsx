// /{owner}/{repo}/settings/rules: the repository's branch rules (HAL-1646), live on the API.
// Anyone who can read the code sees them; an admin can add, change and remove them.
import type { Metadata } from "next";
import { gate } from "@/module/code/loaders.server";
import { getRepo, getRules } from "@/module/code/data.server";
import { RulesView } from "@/module/code/views/RulesView";

type Params = { owner: string; repo: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo } = await params;
  return { title: `Branch rules · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params }: { params: Promise<Params> }) {
  const { owner, repo } = await gate(params);
  const [r, rules] = await Promise.all([getRepo(owner, repo), getRules(owner, repo)]);
  return <RulesView repo={r} rules={rules} />;
}
