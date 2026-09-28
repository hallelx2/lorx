// A repository's runners (HAL-1612): its own, and its owner's account runners, which take its
// jobs too. Admins see them and register runners for it; only the owner drains or removes them.
import runnersCss from "@/module/app/styles/settings-runners";
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import { RunnersPanel, type Loaded, type Runner } from "@/module/app/components/runners/RunnersPanel";
import type { Repo } from "../data.server";
import { CodePage } from "../components/CodePage";
import { RepoSettingsNav } from "../components/RepoSettingsNav";

export function RepoRunnersView({ repo, runners, viewer }: { repo: Repo; runners: Loaded<Runner[]>; viewer: string }) {
  const owner = repo.owner.username;
  const admin = repo.viewer.can.includes("admin");
  return (
    <CodePage repo={repo} tab="settings" extraCss={runnersCss}>
      <div className="split-l">
        <RepoSettingsNav owner={owner} repo={repo.name} active="runners" />
        <div style={{ minWidth: 0 }}>
          {admin ? (
            <RunnersPanel scope={{ kind: "repo", owner, repo: repo.name }} runners={runners} manage={viewer === owner} now={Date.now()} />
          ) : (
            <>
              <div className="ph">
                <div>
                  <h1>Runners</h1>
                  <p>The machines that run this repository&apos;s CI.</p>
                </div>
              </div>
              <div className="empty" data-admins-only="">
                <b>Admins manage runners</b>
                Ask an admin of {owner}/{repo.name} to register a runner or change one.
              </div>
            </>
          )}
        </div>
      </div>
      {admin ? <StepUpDialog /> : null}
    </CodePage>
  );
}
