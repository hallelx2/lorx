// /{owner}/{repo}/settings/secrets: secrets its jobs receive.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { gate } from "@/module/code/loaders.server";
import { getRepo } from "@/module/code/data.server";
import { loadReachingSecrets, loadSecrets } from "@/module/code/settings.server";
import { SecretsView } from "@/module/code/views/SecretsView";

type Params = { owner: string; repo: string };

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { owner, repo } = await params;
  return { title: `Secrets · ${decodeURIComponent(owner)}/${decodeURIComponent(repo)} · Lorx` };
}

export default async function Page({ params }: { params: Promise<Params> }) {
  const { owner, repo } = await gate(params);
  await requireSession(`/${owner}/${repo}/settings/secrets`);
  const r = await getRepo(owner, repo);
  const admin = r.viewer.can.includes("admin");
  const [secrets, reaching] = admin ? await Promise.all([loadSecrets(owner, repo), loadReachingSecrets(r.full_name)]) : [null, null];
  return <SecretsView repo={r} secrets={secrets} reaching={reaching} now={Date.now()} />;
}
