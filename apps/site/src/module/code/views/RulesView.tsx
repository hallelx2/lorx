// A repository's branch rules, in the design's rule cards (design-source/site/settings-rules.html),
// with only what the server enforces: a change request required, force pushes blocked, deletion
// blocked. Editing is for admins; everyone else reads them.
import rulesCss from "@/module/app/styles/settings-rules";
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import type { BranchRule, Repo } from "../data.server";
import { CodePage } from "../components/CodePage";
import { RulesEditor } from "../components/RulesEditor";

export function RulesView({ repo, rules }: { repo: Repo; rules: BranchRule[] }) {
  const admin = repo.viewer.can.includes("admin");
  return (
    <CodePage repo={repo} tab="settings" extraCss={rulesCss}>
      <div style={{ maxWidth: "860px" }}>
        <RulesEditor owner={repo.owner.username} repo={repo.name} defaultBranch={repo.default_branch} rules={rules} admin={admin} />
      </div>
      {admin ? <StepUpDialog /> : null}
    </CodePage>
  );
}
