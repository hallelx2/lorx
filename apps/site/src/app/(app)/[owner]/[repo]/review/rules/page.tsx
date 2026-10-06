// /{owner}/{repo}/review/rules: the rules the repository's reviews run (HAL-2270).
import type { Metadata } from "next";
import { reviewRulesPath } from "@/lib/paths";
import { gate } from "@/module/code/loaders.server";
import { getRepo } from "@/module/code/data.server";
import { loadRules } from "@/module/review/data.server";
import { RulesView } from "@/module/review/views/RulesView";

type Params = { owner: string; repo: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo } = await params;
  return { title: `Rules · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params }: { params: Promise<Params> }) {
  const { owner, repo } = await gate(params, reviewRulesPath);
  const [r, rules] = await Promise.all([getRepo(owner, repo), loadRules()]);
  return <RulesView repo={r} rules={rules} />;
}
