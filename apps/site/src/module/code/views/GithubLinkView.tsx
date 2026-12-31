import type { Loaded } from "@/module/app/server/account";
import { GithubLinkPanel } from "../components/GithubLinkPanel";
import { AdminsOnly, SettingsPage } from "../components/SettingsPage";
import type { Repo } from "../data.server";
import type { GithubLink } from "../settings.server";

export function GithubLinkView({ repo, link, mine }: { repo: Repo; link: Loaded<GithubLink | null> | null; mine: boolean }) {
  return (
    <SettingsPage repo={repo} tab="github">
      {!link ? (
        <AdminsOnly repo={repo} title="Admins manage the GitHub link">
          to link a repository.
        </AdminsOnly>
      ) : link.ok ? (
        <GithubLinkPanel key={link.data?.updated_at ?? "none"} owner={repo.owner.username} repo={repo.name} link={link.data} mine={mine} />
      ) : (
        <section className="panel">
          <div className="none" data-load-error="">
            <b>Couldn&apos;t load the GitHub link</b>
            {link.message}
            {link.requestId ? ` (reference ${link.requestId})` : ""}
          </div>
        </section>
      )}
    </SettingsPage>
  );
}
