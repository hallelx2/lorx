// A repository's branch rules, in the design's rule cards (design-source/site/settings-rules.html),
// with only what the server enforces: a change request required, force pushes blocked, deletion
// blocked. Editing is for admins; everyone else reads them.
import rulesCss from "@/module/app/styles/settings-rules";
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import type { BranchRule, Repo } from "../data.server";
import { CodePage } from "../components/CodePage";
import { RulesEditor } from "../components/RulesEditor";
import { RepoSettingsNav } from "../components/RepoSettingsNav";

export function RulesView({ repo, rules }: { repo: Repo; rules: BranchRule[] }) {
  const admin = repo.viewer.can.includes("admin");
  return (
    <CodePage repo={repo} tab="settings" extraCss={rulesCss}>
      <div className="split-l">
        <RepoSettingsNav owner={repo.owner.username} repo={repo.name} active="rules" />
        <div style={{ minWidth: 0, maxWidth: "860px" }}>
          <RulesEditor owner={repo.owner.username} repo={repo.name} defaultBranch={repo.default_branch} rules={rules} admin={admin} />
        </div>
      </div>
      {admin ? <StepUpDialog /> : null}
    </CodePage>
  );
}
