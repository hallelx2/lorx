// /{owner}/{repo}/cr/{n}/conflicts: the conflict editor, under the repo header, in the change
// request page's styles. When there is nothing to resolve (it merges cleanly now, or it isn't
// open), it says so and links back.
import Link from "next/link";
import css from "@/module/app/styles/change-request";
import { AppPage, PageHead } from "@/module/app/components/AppPage";
import { crPath, repoPath } from "@/lib/paths";
import type { LoadError } from "../data";
import type { Conflicts, CrDetail, Repo } from "../types";
import { ConflictEditor } from "../client/ConflictEditor";
import { StepUpDialog } from "../client/StepUpDialog";
import crCss from "../styles";

type Props = {
  repo: Repo;
  cr: CrDetail;
  conflicts: { data: Conflicts; error?: undefined } | { data?: undefined; error: LoadError };
};

export function CrConflictsView({ repo, cr, conflicts }: Props) {
  const owner = repo.owner.username;
  const n = Number(cr.number);
  const back = (
    <Link className="btn btn-dark btn-s" href={crPath(owner, repo.name, n)}>
      Back to #{n}
    </Link>
  );
  const open = cr.state === "open" || cr.state === "draft";
  let body: React.ReactNode;
  if (!open) {
    body = (
      <div className="box">
        <div className="empty">
          <b>Nothing to resolve</b>
          #{n} is {cr.state}.<div style={{ marginTop: "14px" }}>{back}</div>
        </div>
      </div>
    );
  } else if (conflicts.error) {
    body = (
      <div className="box">
        <div className="empty">
          <b>Couldn’t work out the conflicts</b>
          {conflicts.error.code === "branch_missing" ? "A branch is gone. Push it again, then come back." : conflicts.error.message}
          <div style={{ marginTop: "14px" }}>{back}</div>
        </div>
      </div>
    );
  } else if (conflicts.data.state !== "conflicts" || !conflicts.data.files.length) {
    body = (
      <div className="box">
        <div className="empty">
          <b>{conflicts.data.state === "unrelated" ? "These branches share no history" : "No conflicts"}</b>
          {conflicts.data.state === "unrelated"
            ? `${cr.head.ref} and ${cr.base.ref} started separately, so there is nothing to merge line by line.`
            : `${cr.head.ref} merges cleanly into ${cr.base.ref} now.`}
          <div style={{ marginTop: "14px" }}>{back}</div>
        </div>
      </div>
    );
  } else {
    body = (
      <ConflictEditor
        owner={owner}
        repo={repo.name}
        n={n}
        title={cr.title}
        headRef={cr.head.ref}
        baseRef={cr.base.ref}
        conflicts={conflicts.data}
        canResolve={repo.viewer.can.includes("push") || repo.viewer.can.includes("admin")}
      />
    );
  }
  return (
    <AppPage page="cr-conflicts" css={css + crCss}>
      <PageHead
        eyebrow={
          <>
            <Link href={repoPath(owner, repo.name)}>{repo.name}</Link> · <Link href={crPath(owner, repo.name, n)}>change request #{n}</Link>
          </>
        }
        title="Resolve conflicts"
        sub={cr.title}
      />
      {body}
      <StepUpDialog />
    </AppPage>
  );
}
