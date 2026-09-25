import repoNewCss from "@/module/app/styles/repo-new";
import type { Repo } from "../data.server";
import { CodePage } from "../components/CodePage";
import { EmptyRepo } from "../components/EmptyRepo";

/** A repository nothing has been pushed to: how to push, and a page that notices when you do. */
export function EmptyRepoView({ repo }: { repo: Repo }) {
  return (
    <CodePage repo={repo} extraCss={repoNewCss}>
      <EmptyRepo owner={repo.owner.username} repo={repo.name} defaultBranch={repo.default_branch} https={repo.clone_urls.https} ssh={repo.clone_urls.ssh} />
    </CodePage>
  );
}
