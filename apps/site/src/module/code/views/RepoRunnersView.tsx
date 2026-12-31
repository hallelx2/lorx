// A repository's runners (HAL-1612): its own, and its owner's account runners, which take its
// jobs too. Admins see them and register runners for it; only the owner drains or removes them.
import { RunnersPanel, type Loaded, type Runner } from "@/module/app/components/runners/RunnersPanel";
import type { Repo } from "../data.server";
import { AdminsOnly, SettingsPage } from "../components/SettingsPage";

export function RepoRunnersView({ repo, runners, viewer }: { repo: Repo; runners: Loaded<Runner[]>; viewer: string }) {
  const owner = repo.owner.username;
  return (
    <SettingsPage repo={repo} tab="runners">
      {repo.viewer.can.includes("admin") ? (
        <RunnersPanel scope={{ kind: "repo", owner, repo: repo.name }} runners={runners} manage={viewer === owner} now={Date.now()} />
      ) : (
        <AdminsOnly repo={repo} title="Admins manage runners">
          to register a runner or change one.
        </AdminsOnly>
      )}
    </SettingsPage>
  );
}
