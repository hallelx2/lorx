// /{owner}/{repo}/cr/{n}: one change request: its head, then Conversation, Changes, Commits and
// Checks, filled from the API: the request with its revisions and timeline, its threads, reviews,
// commits and files. The interactive parts (editing, comments, reviews, the merge box, the
// diff) are client leaves; everything they change is re-read from the server, and the page
// follows the request's live events.
import Link from "next/link";
import css from "@/module/app/styles/change-request";
import { AppPage } from "@/module/app/components/AppPage";
import { Ico } from "@/module/app/components/Ico";
import { Icon } from "@/module/app/components/Icon";
import { commitPath, crPath, crsPath, repoPath, treePath } from "@/lib/paths";
import type { DetailData, FilesQuery } from "../data";
import { ago, exact, plural, sha7 } from "../format";
import type { AutoMerge, Commit, Review } from "../types";
import { Initial } from "../components/Avatar";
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
import { ExternalChecks, LinearIssues } from "@/module/code/components/ExternalChecks";
import { CrReview } from "@/module/review/components/CrReview";
import { SevIcons } from "@/module/review/components/SevIcons";
import type { ReviewResult } from "@/module/review/data.server";
import type { RunDetail } from "@/module/actions/format";
import { CATEGORY_WORD, countByCategory, SEVERITY_WORD } from "@/module/review/format";
import reviewCss from "@/module/review/styles";

/** The Review tab's data: the engine's report for the merge base and head, the runs on the head. */
export type CrReviewData = { result: ReviewResult | null; missing?: string; runs: RunDetail[] | { error: string }; now: number };

type Props = DetailData & { me: string | null; fq: FilesQuery; review: CrReviewData };

const STATE: Record<string, [label: string, pill: string]> = {
  open: ["Open", "cached"],
  draft: ["Draft", "out"],
  merged: ["Merged", "passed"],
  closed: ["Closed", "failed"],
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
    <div className="ctl">
      {[...days].map(([day, cs]) => (
        <div key={day} style={{ display: "contents" }}>
          <p className="cday">
            <Ico n="commit" />
            {day}
          </p>
          <div className="panel">
            {cs.map((c) => (
              <div className="crow" key={c.sha}>
                <Initial name={c.author.name} size={24} />
                <div>
                  <p className="t">
                    <Link href={commitPath(owner, repo, c.sha)}>{c.summary}</Link>
                  </p>
                  <p className="m">
                    {c.author.name} · <span title={exact(c.author.at)}>{ago(c.author.at)}</span>
                    {c.signature ? (
                      <>
                        {" · "}
                        {c.signature.verified ? (
                          <span className="sig" title={`Signed${c.signature.signer ? ` by ${c.signature.signer}` : ""}, verified`}>
                            signed
                          </span>
                        ) : (
                          <span className="sig no" title={`Signed, not verified: ${c.signature.reason.replace(/_/g, " ")}`}>
                            unverified
                          </span>
                        )}
                      </>
                    ) : null}
                  </p>
                </div>
                <Link className="iconbtn" href={treePath(owner, repo, c.sha)} aria-label="Browse files at this commit" title="Browse files at this commit">
                  <Ico n="folder" />
                </Link>
                <Link className="sha" href={commitPath(owner, repo, c.sha)}>
                  {c.short_sha}
                </Link>
                <button type="button" className="iconbtn" data-copy={c.sha} data-copy-msg="Commit sha copied." aria-label="Copy the full sha">
                  <Ico n="copy" />
                </button>
              </div>
            ))}
          </div>
        </div>
      ))}
      {total > commits.length ? <p className="cr-note">Showing the first {commits.length} of {total} commits. Check the branch out to see the rest.</p> : null}
    </div>
  );
}

export function CrDetailView({ repo, cr, files, commits, threads, reviews, branches, me, fq, review }: Props) {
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
  const [stateLabel, statePill] = STATE[cr.state] ?? [cr.state, "out"];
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
  const checkout = `git fetch origin ${cr.head.ref} && git switch ${cr.head.ref}`;

  const mergeBox = (at: string) => (
    <MergeBox
at={at}
        gate={cr.merge_blockers ?? []}
        mergeable={cr.mergeable ?? null}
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
  );
  const report = review.result?.report;
  const side = (
    <>
      {mergeBox("-f")}
      <section className="panel" data-od-id="cr-findings">
        <div className="panel-h">
          <h2>Review</h2>
          <div className="r">
            <a className="lnk" href="#review">
              All checks
            </a>
          </div>
        </div>
        {report?.findings.length ? (
          countByCategory(report.findings).map(([category, n, severity]) => (
            <a className="mainrow" key={category} href="#review">
              <span className={severity === "critical" || severity === "high" ? "pill fail" : "pill"}>{CATEGORY_WORD[category]}</span> {n}
              <span className="m">{SEVERITY_WORD[severity].toLowerCase()}</span>
            </a>
          ))
        ) : (
          <p className="mainrow muted">{report ? "No findings in this change." : "Not reviewed yet."}</p>
        )}
      </section>
    </>
  );

  const conversation = (
    <div className="split-r">
      <div style={{ minWidth: 0 }}>
        <LinearIssues issues={cr.linear_issues} />
        <ExternalChecks checks={cr.checks} />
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
                <Initial name={cr.author} size={24} />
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
        <Composer />
      </div>

      <aside className="meta-side cr-side" data-od-id="cr-side">
        {mergeBox("")}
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
                    <Icon id="d-okc" className="s ok" title="Approved" />
                  ) : r.verdict === "request_changes" ? (
                    <Icon id="d-fail" className="s bad" title="Requested changes" />
                  ) : (
                    <Icon id="i-chat" className="s wait" title="Commented" />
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
      side={side}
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
    <AppPage page="cr-detail" css={css + crCss + reviewCss}>
      <SevIcons />
      <CrProvider info={info}>
        <TitleEditor
          eyebrow={
            <>
              <Link href={repoPath(owner, name)}>{name}</Link> · <Link href={crsPath(owner, name)}>change request</Link> #{info.n}
            </>
          }
          sub={
            <>
              <span className={`pill ${statePill}`} data-state="">
                {stateLabel}
              </span>{" "}
              <span className="mono">{cr.head.ref}</span>
              {cr.head.deleted ? " (deleted)" : ""} → <span className="mono">{cr.base.ref}</span>
              {files.data ? ` · ${plural(files.data.files.length, "file")}` : ""}
              {nCommits !== undefined ? ` · ${plural(nCommits, "commit")}` : ""} · by {cr.author ?? "someone"}
            </>
          }
        >
          <div className="dd">
            <button className="btn ghost" data-dd="m-code" aria-expanded="false">
              <Ico n="term" />
              Check out
              <Ico n="chevD" />
            </button>
            <div className="menu" id="m-code" hidden style={{ width: "360px", maxWidth: "calc(100vw - 32px)", padding: "14px" }}>
              <p className="eyebrow" style={{ marginBottom: "8px" }}>
                With bit
              </p>
              <div className="code">
                <span className="ell">bit cr checkout {info.n}</span>
                <button type="button" className="cp" data-copy={`bit cr checkout ${info.n}`} data-copy-msg="Command copied.">
                  Copy
                </button>
              </div>
              <p className="eyebrow" style={{ margin: "14px 0 8px" }}>
                With git
              </p>
              <div className="code">
                <span className="ell" data-co="" title={checkout}>
                  {checkout}
                </span>
                <button type="button" className="cp" data-copy={checkout} data-copy-msg="Command copied.">
                  Copy
                </button>
              </div>
            </div>
          </div>
        </TitleEditor>

          <Tabs
            hash
            className="crtabs"
            panelClass="tabpanel"
            odId="cr-tabs"
            after={
              files.data ? (
                <span className="mono" style={{ marginLeft: "auto", alignSelf: "center", fontSize: "12px" }}>
                  <span className="add">+{files.data.additions}</span> <span className="bad-t">−{files.data.deletions}</span>
                </span>
              ) : null
            }
            tabs={[
              {
                id: "conversation",
                label: (
                  <>
                    Conversation <span className="n">{nComments}</span>
                  </>
                ),
                panel: conversation,
              },
              {
                id: "files",
                label: (
                  <>
                    Changes {files.data ? <span className="n">{files.data.files.length}</span> : null}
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
              {
                id: "commits",
                label: (
                  <>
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
                    Checks {review.result?.report ? <span className="n">{review.result.report.findings.length}</span> : null}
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
            ]}
          />
          <ReviewDialog />
        </CrProvider>
      <StepUpDialog />
      <LiveRefresh
        topics={[`cr:${repo.full_name}#${info.n}`]}
        kinds={["change_request_updated", "change_request_mergeability", "change_request_commented", "change_request_reviewed"]}
      />
    </AppPage>
  );
}
