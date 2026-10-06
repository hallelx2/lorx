// /{owner}/{repo}/cr/{n}: one change request, in the design's ChangeRequestView (its markup and
// CSS classes: .cr-title, .cr-sub, .crtabs, .thread, .merge, .meta-side, .diff, .commit-row),
// filled from the API: the request with its revisions and timeline, its threads, reviews,
// commits and files. The interactive parts (editing, comments, reviews, the merge box, the
// diff) are client leaves; everything they change is re-read from the server, and the page
// follows the request's live events.
import Link from "next/link";
import css from "@/module/app/styles/change-request";
import { AppPageBehaviors } from "@/module/app/behaviors/AppPageBehaviors";
import { Icon } from "@/module/app/components/Icon";
import { commitPath, crPath, treePath } from "@/lib/paths";
import type { DetailData, FilesQuery } from "../data";
import { ago, exact, plural, sha7 } from "../format";
import type { AutoMerge, Commit, Review } from "../types";
import { Initial } from "../components/Avatar";
import { LiveRepoHeader } from "../components/LiveRepoHeader";
import { Timeline } from "../components/Timeline";
import { CrProvider, type CrInfo } from "../client/CrContext";
import { Composer } from "../client/Composer";
import { DiffView } from "../client/DiffView";
import { BaseEditor, BodyEditor, DraftToggle, TitleEditor } from "../client/Editors";
import { LiveRefresh } from "@/components/LiveRefresh";
import { MergeBox } from "../client/MergeBox";
import { ReviewButton, ReviewDialog } from "../client/ReviewButton";
import { RevisionPicker } from "../client/RevisionPicker";
import { StepUpDialog } from "../client/StepUpDialog";
import { Tabs } from "../client/Tabs";
import crCss from "../styles";
import { CrReview } from "@/module/review/components/CrReview";
import { SevIcons } from "@/module/review/components/SevIcons";
import type { ReviewResult } from "@/module/review/data.server";
import type { RunDetail } from "@/module/actions/format";
import reviewCss from "@/module/review/styles";

/** The Review tab's data: the engine's report for the merge base and head, the runs on the head. */
export type CrReviewData = { result: ReviewResult | null; missing?: string; runs: RunDetail[] | { error: string }; now: number };

type Props = DetailData & { me: string | null; fq: FilesQuery; review: CrReviewData };

const STATE: Record<string, [string, string]> = {
  open: ["Open", "i-cr"],
  draft: ["Draft", "i-cr"],
  merged: ["Merged", "i-merge"],
  closed: ["Closed", "d-x"],
};

/** Each reviewer's standing: their latest verdict that is a decision, and whether it is on the latest revision. */
function standing(reviews: Review[]) {
  const latest = new Map<string, Review>();
  for (const r of reviews) {
    if (!r.author) continue;
    const prev = latest.get(r.author);
    if (r.verdict !== "comment" || !prev) latest.set(r.author, r.verdict === "comment" && prev ? prev : r);
  }
  const approvals: string[] = [];
  const changes: string[] = [];
  let stale = 0;
  for (const [who, r] of latest) {
    if (r.verdict === "comment") continue;
    if (r.stale) stale++;
    else if (r.verdict === "approve") approvals.push(who);
    else if (r.verdict === "request_changes") changes.push(who);
  }
  return { latest: [...latest.values()], approvals, changes, stale };
}

function CommitsPanel({ owner, repo, commits, total }: { owner: string; repo: string; commits: Commit[]; total: number }) {
  const days = new Map<string, Commit[]>();
  for (const c of commits) {
    const d = new Date(c.committer.at).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" });
    days.set(d, [...(days.get(d) ?? []), c]);
  }
  if (!commits.length) return <div className="box"><div className="empty"><b>No commits</b>The head has nothing its base lacks.</div></div>;
  return (
    <>
      {[...days].map(([day, cs]) => (
        <div key={day} style={{ marginBottom: "18px" }}>
          <p className="muted" style={{ fontSize: "13px", marginBottom: "10px" }}>
            Commits on {day}
          </p>
          <div className="box rows">
            {cs.map((c) => (
              <div className="commit-row" key={c.sha}>
                <Icon id="i-commit" />
                <div>
                  <b>
                    <Link href={commitPath(owner, repo, c.sha)}>{c.summary}</Link>
                  </b>
                  <div className="sub">
                    <Initial name={c.author.name} className="av-s" />
                    <span title={exact(c.author.at)}>
                      {c.author.name} committed {ago(c.author.at)}
                    </span>
                    {c.signature ? (
                      c.signature.verified ? (
                        <span title={`Signed${c.signature.signer ? ` by ${c.signature.signer}` : ""}, verified`} style={{ display: "inline-flex", alignItems: "center", gap: "4px", color: "var(--accent-text)" }}>
                          <Icon id="d-shield" />
                          Verified
                        </span>
                      ) : (
                        <span title={`Signed, not verified: ${c.signature.reason.replace(/_/g, " ")}`}>Unverified</span>
                      )
                    ) : null}
                  </div>
                </div>
                <div className="r">
                  <code>{c.short_sha}</code>
                  <button className="icon-btn sm" data-copy={c.sha} data-copy-msg="Commit sha copied." aria-label="Copy the full sha">
                    <Icon id="d-copy" />
                  </button>
                  <Link className="icon-btn sm" href={treePath(owner, repo, c.sha)} aria-label="Browse files at this commit">
                    <Icon id="i-code" />
                  </Link>
                </div>
              </div>
            ))}
          </div>
        </div>
      ))}
      {total > commits.length ? <p className="cr-note">Showing the first {commits.length} of {total} commits. Check the branch out to see the rest.</p> : null}
    </>
  );
}

export function CrDetailView({ repo, cr, files, commits, threads, reviews, branches, openCount, me, fq, review }: Props) {
  const owner = repo.owner.username;
  const name = repo.name;
  const latestRev = cr.revisions[cr.revisions.length - 1];
  const info: CrInfo = {
    owner,
    repo: name,
    n: Number(cr.number),
    title: cr.title,
    body: cr.body,
    state: cr.state,
    author: cr.author ?? null,
    me,
    canEdit: cr.viewer.can_edit,
    isAdmin: repo.viewer.can.includes("admin"),
    headSha: cr.head.sha,
    headRef: cr.head.ref,
    baseRef: cr.base.ref,
    latestRevision: latestRev?.number ?? 1,
  };
  const [stateLabel, stateIcon] = STATE[cr.state] ?? [cr.state, "i-cr"];
  const nCommits = commits.data ? Number(commits.data.total) : undefined;
  const allThreads = threads.data?.threads ?? [];
  const nComments = allThreads.reduce((s, t) => s + t.comments.filter((c) => !c.deleted).length, 0) + reviews.filter((r) => r.body.trim()).length;
  const st = standing(reviews);
  const reverts = cr.timeline
    .filter((e) => e.kind === "revert_opened")
    .map((e) => {
      const d = e.data as { number?: number; branch?: string };
      return { number: Number(d.number), branch: String(d.branch ?? "") };
    });
  const showingLatest = !fq.since && (!fq.revision || fq.revision === latestRev?.number);
  const shownRev = fq.since ? null : (fq.revision ?? latestRev?.number ?? null);
  const shownRevision = cr.revisions.find((r) => r.number === shownRev) ?? latestRev;
  const merging = cr.state === "merged" ? "merged" : "wants to merge";
  const checkout = `git fetch origin ${cr.head.ref} && git switch ${cr.head.ref}`;

  const conversation = (
    <div className="split-r">
      <div style={{ minWidth: 0 }}>
        {threads.error ? (
          <p className="cr-err" role="alert" style={{ marginBottom: "12px" }}>
            <Icon id="d-fail" />
            <span>Couldn’t load the comments: {threads.error.message}</span>
          </p>
        ) : null}
        <Timeline
          ctx={{ owner, repo: name, n: info.n, baseRef: cr.base.ref }}
          timeline={cr.timeline}
          threads={allThreads}
          reviews={reviews}
          first={
            <div className="tl-item">
              <div className="tl-av">
                <Initial name={cr.author} size={32} ring />
              </div>
              <BodyEditor
                header={
                  <>
                    <b>{cr.author ?? "someone"}</b>
                    <span className="when" title={exact(cr.created_at)}>
                      opened this {ago(cr.created_at)}
                    </span>
                    <span className="lb" style={{ marginLeft: "6px" }}>
                      Author
                    </span>
                    {cr.imported?.from ? (
                      <a className="lb" style={{ marginLeft: "6px" }} href={cr.imported.from} target="_blank" rel="noopener noreferrer nofollow">
                        Imported from GitHub
                      </a>
                    ) : null}
                  </>
                }
              />
            </div>
          }
        />
        <MergeBox
gate={cr.merge_blockers ?? []}           mergeable={cr.mergeable ?? null}
          autoMerge={cr.auto_merge ?? null}
          autoMergeKnown={"auto_merge" in cr}
          approvals={st.approvals}
          changesRequested={st.changes}
          staleReviews={st.stale}
          headDeleted={cr.head.deleted}
          mergedBy={cr.merged_by ?? null}
          mergeSha={cr.merge_sha ?? null}
          mergedAt={cr.merged_at ?? null}
          closedAt={cr.closed_at ?? null}
          reverts={reverts}
        />
        <Composer />
      </div>

      <aside className="meta-side sticky" data-od-id="cr-side">
        <section>
          <h3>Reviews</h3>
          {st.latest.length ? (
            <div className="rv">
              {st.latest.map((r) => (
                <div key={r.id}>
                  <Initial name={r.author} className="av-s" />
                  {r.author === me ? "you" : r.author}
                  {r.stale ? <span className="lb">outdated</span> : null}
                  {r.verdict === "approve" ? (
                    <svg className="s ok" aria-label="Approved">
                      <use href="#d-okc" />
                    </svg>
                  ) : r.verdict === "request_changes" ? (
                    <svg className="s bad" aria-label="Requested changes">
                      <use href="#d-fail" />
                    </svg>
                  ) : (
                    <svg className="s wait" aria-label="Commented">
                      <use href="#i-chat" />
                    </svg>
                  )}
                </div>
              ))}
            </div>
          ) : (
            <p className="muted" style={{ fontSize: "13px" }}>
              No reviews yet.
            </p>
          )}
          <ReviewButton style={{ marginTop: "12px", width: "100%" }} />
        </section>
        <BaseEditor branches={branches.map((b) => b.name)} />
        <DraftToggle />
        <section>
          <h3>Revisions</h3>
          <div className="rev-list">
            {[...cr.revisions].reverse().map((r) =>
              r.number === shownRev && !fq.since ? (
                <span className="cur" key={r.number}>
                  {r.number}
                  <code>{sha7(r.head_sha)}</code>
                  {r.forced ? <span className="lb">forced</span> : null}
                  <small title={exact(r.created_at)}>{ago(r.created_at)}</small>
                </span>
              ) : (
                <Link key={r.number} href={`?revision=${r.number}#files`} scroll={false}>
                  {r.number}
                  <code>{sha7(r.head_sha)}</code>
                  {r.forced ? <span className="lb">forced</span> : null}
                  <small title={exact(r.created_at)}>{ago(r.created_at)}</small>
                </Link>
              ),
            )}
          </div>
        </section>
        <section>
          <h3>Details</h3>
          <div className="prov">
            <div>
              Head <b>{cr.head.ref}</b> at <code style={{ fontSize: "12px" }}>{sha7(cr.head.sha)}</code>
              {cr.head.deleted ? " (deleted)" : ""}
            </div>
            <div>
              Base <b>{cr.base.ref}</b> at <code style={{ fontSize: "12px" }}>{sha7(cr.base.sha)}</code>
            </div>
            <div>{cr.merge_base ? <>Merge base <code style={{ fontSize: "12px" }}>{sha7(cr.merge_base)}</code></> : "No shared history with the base"}</div>
            <div title={exact(cr.updated_at)}>Updated {ago(cr.updated_at)}</div>
          </div>
        </section>
      </aside>
    </div>
  );

  const filesPanel = files.data ? (
    <DiffView
      files={files.data.files}
      truncated={files.data.files_truncated}
      additions={files.data.additions}
      deletions={files.data.deletions}
      revision={shownRev}
      sinceRevision={fq.since}
      toSha={files.data.to}
      threads={allThreads}
      commentable={showingLatest && !!me}
      scope={
        <>
          <RevisionPicker revisions={cr.revisions.map((r) => ({ number: r.number, short: sha7(r.head_sha), forced: r.forced }))} revision={fq.revision} since={fq.since} />
          <ReviewButton />
        </>
      }
    />
  ) : (
    <p className="cr-err" role="alert">
      <Icon id="d-fail" />
      <span>Couldn’t load the files: {files.error.message}</span>
    </p>
  );

  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css + crCss + reviewCss }} />
      <SevIcons />
      <LiveRepoHeader repo={repo} rtab="crs" openCount={openCount} />
      <main id="main" className="wrap page">
        <CrProvider info={info}>
          <header data-od-id="cr-header">
            <TitleEditor>
              <div className="dd">
                <button className="btn btn-dark btn-s" data-dd="m-code" aria-expanded="false">
                  <Icon id="i-code" />
                  Code
                  <Icon id="d-chev-d" />
                </button>
                <div className="menu" id="m-code" hidden style={{ minWidth: "340px", padding: "12px" }}>
                  <div className="menu-h" style={{ padding: "0 0 8px" }}>
                    Check it out locally
                  </div>
                  <div style={{ display: "flex", gap: "8px" }}>
                    <input className="inp mono" readOnly defaultValue={checkout} data-co="" aria-label="Checkout command" />
                    <button className="icon-btn sm" data-copy-from="[data-co]" aria-label="Copy" style={{ boxShadow: "inset 0 0 0 1px var(--line)", width: "40px", height: "40px" }}>
                      <Icon id="d-copy" />
                    </button>
                  </div>
                  <p className="muted" style={{ fontSize: "12.5px", marginTop: "8px" }}>
                    Or with bit: <code>bit cr checkout {info.n}</code>
                  </p>
                </div>
              </div>
            </TitleEditor>
            <div className="cr-sub">
              <span className={`state ${cr.state}`} data-state="">
                <Icon id={stateIcon} />
                <span>{stateLabel}</span>
              </span>
              <span>
                <b>{cr.author ?? "Someone"}</b> {merging} {nCommits !== undefined ? <b>{plural(nCommits, "commit")}</b> : "commits"} into <code>{cr.base.ref}</code> from <code>{cr.head.ref}</code>
                {cr.head.deleted ? " (deleted)" : ""}
              </span>
            </div>
          </header>

          <Tabs
            hash
            className="crtabs"
            panelClass="tabpanel"
            odId="cr-tabs"
            after={
              files.data ? (
                <span style={{ marginLeft: "auto", alignSelf: "center", font: "500 13px var(--mono)" }}>
                  <span style={{ color: "oklch(0.55 0.15 152)" }}>+{files.data.additions}</span> <span className="bad-t">−{files.data.deletions}</span>
                </span>
              ) : null
            }
            tabs={[
              {
                id: "conversation",
                label: (
                  <>
                    <Icon id="i-chat" />
                    Conversation <span className="n">{nComments}</span>
                  </>
                ),
                panel: conversation,
              },
              {
                id: "commits",
                label: (
                  <>
                    <Icon id="i-commit" />
                    Commits {nCommits !== undefined ? <span className="n">{nCommits}</span> : null}
                  </>
                ),
                panel: commits.data ? (
                  <CommitsPanel owner={owner} repo={name} commits={commits.data.items} total={Number(commits.data.total)} />
                ) : (
                  <p className="cr-err" role="alert">
                    <Icon id="d-fail" />
                    <span>Couldn’t load the commits: {commits.error.message}</span>
                  </p>
                ),
              },
              {
                id: "review",
                label: (
                  <>
                    <Icon id="d-shield" />
                    Review {review.result?.report ? <span className="n">{review.result.report.findings.length}</span> : null}
                  </>
                ),
                panel: (
                  <CrReview
                    owner={owner}
                    repo={name}
                    result={review.result}
                    missing={review.missing}
                    runs={review.runs}
                    files={files.data && showingLatest ? files.data.files.map((f) => ({ path: f.path, additions: f.additions, deletions: f.deletions })) : []}
                    additions={files.data && showingLatest ? files.data.additions : undefined}
                    deletions={files.data && showingLatest ? files.data.deletions : undefined}
                    now={review.now}
                  />
                ),
              },
              {
                id: "files",
                label: (
                  <>
                    <Icon id="d-file" />
                    Files changed {files.data ? <span className="n">{files.data.files.length}</span> : null}
                  </>
                ),
                panel: (
                  <>
                    {!showingLatest ? (
                      <p className="cr-note" style={{ marginBottom: "14px" }}>
                        {fq.since ? (
                          <>
                            Showing only what changed since revision <b>{fq.since}</b>.
                          </>
                        ) : (
                          <>
                            Showing revision <b>{shownRevision?.number}</b> ({sha7(shownRevision?.head_sha)}), not the latest.
                          </>
                        )}{" "}
                        <Link href={`${crPath(owner, name, info.n)}#files`} scroll={false} style={{ textDecoration: "underline" }}>
                          Show the latest
                        </Link>
                        . Comments go on the latest revision.
                      </p>
                    ) : null}
                    {filesPanel}
                  </>
                ),
              },
            ]}
          />
          <ReviewDialog />
        </CrProvider>
      </main>
      <StepUpDialog />
      <LiveRefresh
        topics={[`cr:${repo.full_name}#${info.n}`]}
        kinds={["change_request_updated", "change_request_mergeability", "change_request_commented", "change_request_reviewed"]}
      />
      <AppPageBehaviors page="cr-detail" body={{ nav: "crs", rtab: "crs" }} />
    </>
  );
}
