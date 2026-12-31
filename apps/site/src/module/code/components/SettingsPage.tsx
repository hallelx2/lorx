// A repository settings page: the design's heading, its settings menu, and the page's panels.
// General, Webhooks and Plan are not listed: the API has nothing behind them yet.
import Link from "next/link";
import { repoAccessPath, repoGithubPath, repoPath, repoRulesPath, repoRunnersPath, repoSecretsPath } from "@/lib/paths";
import { ScrollNav } from "@/module/app/components/ScrollNav";
import { AppPage, PageHead } from "@/module/app/components/AppPage";
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import type { Repo } from "../data.server";

const PAGES = [
  ["rules", "Branch rules", repoRulesPath],
  ["secrets", "Secrets", repoSecretsPath],
  ["runners", "Runners", repoRunnersPath],
  ["github", "GitHub link", repoGithubPath],
  ["access", "Access", repoAccessPath],
] as const;

export type SettingsTab = (typeof PAGES)[number][0];

export function SettingsPage({ repo, tab, children }: { repo: Repo; tab: SettingsTab; children: React.ReactNode }) {
  const owner = repo.owner.username;
  return (
    <AppPage page="repo-settings">
      <PageHead eyebrow={<Link href={repoPath(owner, repo.name)}>{repo.name}</Link>} title="Settings" />
      <div className="setgrid">
        <ScrollNav current={tab} className="snav" aria-label="Repository settings" data-repo-settings-nav="">
          {PAGES.map(([id, label, path]) => (
            <Link key={id} href={path(owner, repo.name)} className={id === tab ? "on" : undefined} aria-current={id === tab ? "page" : undefined}>
              {label}
            </Link>
          ))}
        </ScrollNav>
        <div className="stack">{children}</div>
      </div>
      {repo.viewer.can.includes("admin") ? <StepUpDialog /> : null}
    </AppPage>
  );
}

/** What a settings page says to someone who may read the repository but not run it. */
export function AdminsOnly({ repo, title, children }: { repo: Repo; title: string; children: React.ReactNode }) {
  return (
    <section className="panel" data-admins-only="">
      <div className="none">
        <b>{title}</b>
        Ask an admin of {repo.full_name} {children}
      </div>
    </section>
  );
}
