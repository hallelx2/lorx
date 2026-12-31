// A repository's branch rules, with only what the server enforces: a change request required,
// CI passed, the review clean enough, force pushes and deletion blocked. The design's approval
// count and rule-level auto-merge are not here: no rule stores them.
import type { BranchRule, Repo } from "../data.server";
import { RulesEditor } from "../components/RulesEditor";
import { SettingsPage } from "../components/SettingsPage";

export function RulesView({ repo, rules }: { repo: Repo; rules: BranchRule[] }) {
  return (
    <SettingsPage repo={repo} tab="rules">
      <RulesEditor owner={repo.owner.username} repo={repo.name} defaultBranch={repo.default_branch} rules={rules} admin={repo.viewer.can.includes("admin")} />
    </SettingsPage>
  );
}
