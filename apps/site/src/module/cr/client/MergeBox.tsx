"use client";
// The merge box (the design's .merge): what stands between the request and its base, and the
// controls to merge it three ways, arm auto-merge, revert it once merged, or reopen it once
// closed. Merging sends the head the page shows (`head_sha`), so a push since then is refused
// (`moved`) rather than merged unseen. Every refusal is said in plain words, with the way out.
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState } from "react";
import type { components } from "@lorx/api";
import { Icon } from "@/module/app/components/Icon";
import { commitPath, crPath } from "@/lib/paths";
import { When } from "../components/When";
import { crConflictsPath, METHOD_DONE, METHOD_LABEL, sha7 } from "../format";
import type { AutoMerge, Mergeable, MergeMethod } from "../types";
import { crParams, useCr } from "./CrContext";
import { api, LorxApiError, messageOf, send } from "./mutate";

/** One reason the base's branch rules give for not merging yet (HAL-1504). */
type GateBlocker = components["schemas"]["Blocker"];

type Props = {
  /** Told apart where the page draws the box twice (Conversation and Changes): its fields' ids. */
  at?: string;
  mergeable: Mergeable | null;
  /** The merge gate: CI on the head and the review's findings, as the base's rules ask. */
  gate: GateBlocker[];
  autoMerge: AutoMerge | null;
  /** Whether the server knows about auto-merge at all (the field is in its answer). */
  autoMergeKnown: boolean;
  approvals: string[];
  changesRequested: string[];
  staleReviews: number;
  headDeleted: boolean;
  mergedBy: string | null;
  mergeSha: string | null;
  mergedAt: string | null;
  closedAt: string | null;
  reverts: { number: number; branch: string }[];
};

type Problem = { text: React.ReactNode; action?: React.ReactNode };

const METHODS: [MergeMethod, string][] = [
  ["squash", "One commit on the base, authored by the change’s author."],
  ["merge", "Keep every commit and add a merge commit."],
  ["rebase", "Replay each commit on the base, one by one."],
];

function toast(m: string) {
  (window as unknown as { LorxApp?: { toast: (m: string) => void } }).LorxApp?.toast(m);
}

export function MergeBox(p: Props) {
  const at = p.at ?? "";
  const cr = useCr();
  const router = useRouter();
  const [method, setMethod] = useState<MergeMethod>("squash");
  const [deleteBranch, setDeleteBranch] = useState(true);
  const [editMsg, setEditMsg] = useState(false);
  const defaults = (m: MergeMethod) =>
    m === "squash" ? { title: `${cr.title} (#${cr.n})`, message: cr.body } : m === "merge" ? { title: `Merge change request #${cr.n} from ${cr.headRef}`, message: cr.title } : { title: "", message: "" };
  const [title, setTitle] = useState(defaults("squash").title);
  const [message, setMessage] = useState(defaults("squash").message);
  const [touched, setTouched] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [revertOpen, setRevertOpen] = useState(false);
  const [revertTitle, setRevertTitle] = useState(`Revert "${cr.title}"`);
  const [revertDraft, setRevertDraft] = useState(false);

  const pickMethod = (m: MergeMethod) => {
    setMethod(m);
    if (!touched) {
      setTitle(defaults(m).title);
      setMessage(defaults(m).message);
    }
    (window as unknown as { LorxApp?: { closeMenus: () => void } }).LorxApp?.closeMenus();
  };

  const reload = (
    <button type="button" className="btn btn-dark btn-xs" onClick={() => router.refresh()}>
      Reload
    </button>
  );

  const explain = (e: unknown): Problem => {
    if (!(e instanceof LorxApiError)) return { text: messageOf(e) };
    const files = (e.fields?.files ?? "").split("\n").filter(Boolean);
    switch (e.code) {
      case "conflicts":
        return {
          text: (
            <>
              It conflicts with <code>{cr.baseRef}</code>
              {files.length ? <> in {files.join(", ")}</> : null}. Resolve the conflicts, then merge.
            </>
          ),
          action: (
            <Link className="btn btn-dark btn-xs" href={crConflictsPath(cr.owner, cr.repo, cr.n)}>
              Resolve conflicts
            </Link>
          ),
        };
      case "draft":
        return { text: "It’s a draft. Mark it ready for review, then merge it.", action: readyButton };
      case "moved":
        return { text: "The branches moved since this page loaded (someone pushed). Reload to see what changed, then merge again.", action: reload };
      case "nothing_to_merge":
        return { text: <>There’s nothing to merge: <code>{cr.baseRef}</code> already has everything in <code>{cr.headRef}</code>.</> };
      case "rebase_conflicts":
        return { text: <>Its commits don’t replay cleanly onto <code>{cr.baseRef}</code> one by one, so it can’t be rebased. Squash it or merge it with a merge commit instead.</> };
      case "rebase_merge_commits":
        return { text: "The branch holds a merge commit (resolving conflicts makes one), and merge commits can’t be rebased. Squash it or merge it with a merge commit instead." };
      case "refused":
        return { text: <>A branch rule refused the merge: {e.message}</> };
      case "checks":
        return { text: <>The branch rules on <code>{cr.baseRef}</code> stop it for now: {e.message}</>, action: reload };
      case "branch_missing":
        return { text: <>A branch is gone: {e.message} Push it again to merge.</> };
      case "unrelated":
        return { text: <><code>{cr.headRef}</code> and <code>{cr.baseRef}</code> share no history, so they can’t be merged.</> };
      case "change_request_closed":
        return { text: "It was closed or merged while this page was open. Reload to see it.", action: reload };
      case "not_found":
        if (e.message.startsWith("No route")) return { text: "This Lorx server doesn’t have that yet. It arrives with the next server release." };
        return { text: e.message };
      default:
        return { text: messageOf(e) };
    }
  };

  const run = async (what: string, fn: () => Promise<unknown>, after?: (r: unknown) => void) => {
    setBusy(what);
    setProblem(null);
    try {
      const r = await fn();
      after?.(r);
      router.refresh();
    } catch (e) {
      setProblem(explain(e));
    } finally {
      setBusy(null);
    }
  };

  const ready = () =>
    run("ready", () => send((headers) => api().PATCH("/api/v1/repos/{owner}/{repo}/crs/{number}", { params: crParams(cr), headers, body: { draft: false } })), () => toast("Marked ready for review."));
  const readyButton = cr.canEdit ? (
    <button type="button" className="btn btn-dark btn-xs" disabled={!!busy} onClick={() => void ready()}>
      Ready for review
    </button>
  ) : undefined;

  const withMsg = method !== "rebase" && editMsg;
  const merge = () =>
    run(
      "merge",
      () =>
        send((headers) =>
          api().POST("/api/v1/repos/{owner}/{repo}/crs/{number}/merge", {
            params: crParams(cr),
            headers,
            body: {
              method,
              head_sha: cr.headSha,
              delete_branch: deleteBranch,
              commit_title: withMsg && title.trim() ? title.trim() : null,
              commit_message: withMsg ? message : null,
            },
          }),
        ),
      (r) => {
        const m = r as { merge_sha: string; branch_deleted: boolean };
        toast(`Merged into ${cr.baseRef} at ${sha7(m.merge_sha)}${m.branch_deleted ? `; ${cr.headRef} deleted` : ""}.`);
      },
    );
  const arm = () =>
    run(
      "arm",
      () =>
        send((headers) =>
          api().PUT("/api/v1/repos/{owner}/{repo}/crs/{number}/auto-merge", { params: crParams(cr), headers, body: { method, delete_branch: deleteBranch, commit_title: withMsg && title.trim() ? title.trim() : null, commit_message: withMsg ? message : null } }),
        ),
      () => toast("Auto-merge is on. It merges as soon as nothing stands in the way."),
    );
  const disarm = () =>
    run(
      "disarm",
      () => send((headers) => api().DELETE("/api/v1/repos/{owner}/{repo}/crs/{number}/auto-merge", { params: crParams(cr), headers })),
      () => toast("Auto-merge is off."),
    );
  const reopen = () =>
    run("reopen", () => send((headers) => api().POST("/api/v1/repos/{owner}/{repo}/crs/{number}/reopen", { params: crParams(cr), headers })), () => toast("Reopened."));
  const revert = async () => {
    setBusy("revert");
    setProblem(null);
    try {
      const created = await send((headers) =>
        api().POST("/api/v1/repos/{owner}/{repo}/crs/{number}/revert", {
          params: crParams(cr),
          headers,
          body: { title: revertTitle.trim() || null, draft: revertDraft },
        }),
      );
      toast(`Opened #${created.number} to revert #${cr.n}.`);
      router.push(crPath(cr.owner, cr.repo, created.number));
    } catch (e) {
      const err = e as LorxApiError;
      if (err instanceof LorxApiError) {
        const files = (err.fields?.files ?? "").split("\n").filter(Boolean);
        const words: Record<string, React.ReactNode> = {
          not_merged: "It isn’t merged, so there’s nothing to revert.",
          revert_unknown: "It was merged before Lorx recorded what merges bring in, and not with a merge commit, so Lorx can’t tell exactly what to take back. Revert it locally with git.",
          revert_conflicts: <>Later changes touch the same lines{files.length ? <> in {files.join(", ")}</> : null}, so it can’t be reverted automatically. Revert it locally and resolve the conflicts.</>,
          nothing_to_revert: <><code>{cr.baseRef}</code> no longer holds this change: there’s nothing to revert.</>,
          branch_missing: <>The base branch <code>{cr.baseRef}</code> is gone.</>,
          refused: <>A branch rule refused the revert branch: {err.message}</>,
          moved: "The base moved while reverting. Try again.",
        };
        setProblem({ text: words[err.code] ?? messageOf(e) });
      } else setProblem({ text: messageOf(e) });
      setBusy(null);
    }
  };

  const problemBox = problem ? (
    <div className="merge-row" role="alert">
      <Icon id="d-fail" className="bad" />
      <div>
        <b>That didn’t work</b>
        <span className="d">{problem.text}</span>
      </div>
      <span style={{ display: "flex", gap: "6px" }}>
        {problem.action}
        <button type="button" className="lnk" onClick={() => setProblem(null)}>
          Dismiss
        </button>
      </span>
    </div>
  ) : null;

  /* ─── merged ─── */
  if (cr.state === "merged") {
    return (
      <div className="merge" data-od-id="merge-box">
      <div className="panel-h">
        <h2>Merge</h2>
      </div>
        {problemBox}
        {p.reverts.map((r) => (
          <div className="merge-row" key={r.number}>
            <Icon id="d-history" />
            <div>
              <b>
                Reverted in <Link href={crPath(cr.owner, cr.repo, r.number)}>#{r.number}</Link>
              </b>
              <span className="d">From the branch {r.branch}.</span>
            </div>
            <span></span>
          </div>
        ))}
        {revertOpen ? (
          <div className="merge-msg">
            <div className="field">
              <label htmlFor={`rv-title${at}`}>Title of the revert</label>
              <input id={`rv-title${at}`} className="inp" value={revertTitle} onChange={(e) => setRevertTitle(e.target.value)} />
            </div>
            <label className="check" style={{ fontSize: "13.5px" }}>
              <input type="checkbox" checked={revertDraft} onChange={(e) => setRevertDraft(e.target.checked)} />
              Open it as a draft
            </label>
            <p className="muted" style={{ fontSize: "12.5px" }}>
              Lorx makes one commit that takes back what #{cr.n} brought into {cr.baseRef}, on a new branch, and opens a change request from it. Nothing changes on {cr.baseRef} until that merges.
            </p>
          </div>
        ) : null}
        <div className="merge-acts merge-done">
          <Icon id="i-merge" />
          <b>Merged into {cr.baseRef}</b>
          <span className="why">
            {p.mergedBy ? `by ${p.mergedBy} ` : ""}
            {p.mergedAt ? <When at={p.mergedAt} /> : null}
            {p.mergeSha ? (
              <>
                {" · "}
                <Link href={commitPath(cr.owner, cr.repo, p.mergeSha)}>
                  <code>{sha7(p.mergeSha)}</code>
                </Link>
              </>
            ) : null}
            {p.headDeleted ? ` · ${cr.headRef} deleted` : ""}
          </span>
          <div className="r">
            {revertOpen ? (
              <>
                <button type="button" className="btn btn-ghost btn-xs" onClick={() => setRevertOpen(false)}>
                  Cancel
                </button>
                <button type="button" className="btn btn-dark btn-xs" disabled={busy === "revert"} onClick={() => void revert()}>
                  {busy === "revert" ? "Reverting…" : "Open the revert"}
                </button>
              </>
            ) : (
              <button type="button" className="btn btn-ghost btn-xs" onClick={() => setRevertOpen(true)} data-revert="">
                <Icon id="d-history" />
                Revert
              </button>
            )}
          </div>
        </div>
      </div>
    );
  }

  /* ─── closed ─── */
  if (cr.state === "closed") {
    return (
      <div className="merge" data-od-id="merge-box">
      <div className="panel-h">
        <h2>Merge</h2>
      </div>
        {problemBox}
        <div className="merge-acts merge-done">
          <Icon id="d-x" />
          <b>Closed without merging</b>
          <span className="why">{p.closedAt ? <When at={p.closedAt} /> : null}</span>
          {cr.canEdit ? (
            <div className="r">
              <button type="button" className="btn btn-dark btn-xs" disabled={busy === "reopen"} onClick={() => void reopen()}>
                {busy === "reopen" ? "Reopening…" : "Reopen"}
              </button>
            </div>
          ) : null}
        </div>
      </div>
    );
  }

  /* ─── open or draft ─── */
  const m = p.mergeable;
  const draft = cr.state === "draft";
  const clean = m?.state === "clean";
  const blockers: string[] = [];
  if (draft) blockers.push("a draft");
  if (m?.state === "conflicts") blockers.push("conflicts");
  if (m?.state === "unrelated") blockers.push("no shared history");
  if (p.headDeleted) blockers.push("the branch is deleted");
  if (p.gate.some((g) => g.kind === "checks")) blockers.push(p.gate.find((g) => g.kind === "checks")?.pending ? "CI still running" : "CI didn’t pass");
  if (p.gate.some((g) => g.kind === "review")) blockers.push("review findings");
  const canMerge = cr.canEdit && !draft && clean && !p.headDeleted && p.gate.length === 0;

  return (
    <div className="merge" data-od-id="merge-box">
      <div className="panel-h">
        <h2>Merge</h2>
      </div>
      {problemBox}
      {draft ? (
        <div className="merge-row">
          <Icon id="d-edit" />
          <div>
            <b>This is a draft</b>
            <span className="d">A draft can’t merge. Mark it ready when it’s ready for review.</span>
          </div>
          {readyButton ?? <span></span>}
        </div>
      ) : null}
      {p.changesRequested.length ? (
        <div className="merge-row">
          <Icon id="d-fail" className="bad" />
          <div>
            <b>Changes requested by {p.changesRequested.join(", ")}</b>
            <span className="d">On the latest revision.</span>
          </div>
          <span></span>
        </div>
      ) : null}
      <div className="merge-row">
        {p.approvals.length ? <Icon id="d-okc" className="ok" /> : <Icon id="d-wait" />}
        <div>
          <b>{p.approvals.length ? `Approved by ${p.approvals.join(", ")}` : "No approvals yet"}</b>
          <span className="d">
            {p.approvals.length ? "On the latest revision." : "Reviews are welcome, not required: this repository has no approval rule."}
            {p.staleReviews ? ` ${p.staleReviews} earlier review${p.staleReviews === 1 ? " was" : "s were"} on an older revision.` : ""}
          </span>
        </div>
        <span></span>
      </div>
      {p.headDeleted ? (
        <div className="merge-row">
          <Icon id="d-fail" className="bad" />
          <div>
            <b>
              <code>{cr.headRef}</code> was deleted
            </b>
            <span className="d">Push it again to merge this; the change request keeps its last state.</span>
          </div>
          <span></span>
        </div>
      ) : null}
      <div className="merge-row" data-mergeable={m?.state ?? "none"}>
        {!m || m.state === "unknown" ? (
          <Icon id="d-run" className="spin" />
        ) : m.state === "clean" ? (
          <Icon id="d-okc" className="ok" />
        ) : (
          <Icon id="d-fail" className="bad" />
        )}
        <div>
          <b>
            {!m || m.state === "unknown" ? (
              <>Checking whether it merges cleanly…</>
            ) : m.state === "clean" ? (
              <>
                No conflicts with <code>{cr.baseRef}</code>
              </>
            ) : m.state === "conflicts" ? (
              <>
                Conflicts with <code>{cr.baseRef}</code> in {m.conflicts.length} file{m.conflicts.length === 1 ? "" : "s"}
              </>
            ) : (
              <>
                No shared history with <code>{cr.baseRef}</code>
              </>
            )}
          </b>
          <span className="d">
            {!m || m.state === "unknown"
              ? "This updates by itself in a moment."
              : m.state === "conflicts"
                ? m.conflicts.join(", ")
                : m.state === "unrelated"
                  ? "The branches started separately, so they can’t be merged."
                  : m.checked_at ? <>Checked <When at={m.checked_at} />.</> : null}
          </span>
        </div>
        {m?.state === "conflicts" ? (
          <Link className="btn btn-dark btn-xs" href={crConflictsPath(cr.owner, cr.repo, cr.n)}>
            Resolve conflicts
          </Link>
        ) : (
          <span></span>
        )}
      </div>
      {p.gate.map((g, i) => (
        <div className="merge-row" key={`${g.kind}-${i}`} data-gate={g.kind} data-gate-pending={g.pending ? "" : undefined}>
          {g.pending ? <Icon id="d-run" className="spin" /> : <Icon id="d-fail" className="bad" />}
          <div>
            <b>{g.kind === "checks" ? (g.pending ? "Waiting for CI" : "CI didn’t pass") : "The review found something to fix first"}</b>
            <span className="d">{g.message}</span>
            {g.details.length ? (
              <ul className="gate-details" style={{ margin: "6px 0 0", paddingLeft: "18px", fontSize: "13px", color: "var(--muted)" }}>
                {g.details.map((d) => (
                  <li key={d}>
                    <code style={{ fontSize: "12px" }}>{d}</code>
                  </li>
                ))}
              </ul>
            ) : null}
          </div>
          {g.kind === "review" ? (
            <Link className="btn btn-ghost btn-xs" href={`${crPath(cr.owner, cr.repo, cr.n)}#review`}>
              See the review
            </Link>
          ) : (
            <span></span>
          )}
        </div>
      ))}
      {p.autoMerge ? (
        <div className="merge-row" data-auto-merge="on">
          <Icon id="d-clock" className="ok" />
          <div>
            <b>Auto-merge is on</b>
            <span className="d">
              It will {METHOD_LABEL[(p.autoMerge.method as MergeMethod) ?? "merge"]?.toLowerCase() ?? p.autoMerge.method} as soon as nothing stands in the way
              {p.autoMerge.delete_branch ? `, then delete ${cr.headRef}` : ""}. Armed by {p.autoMerge.enabled_by ?? "someone"} <When at={p.autoMerge.enabled_at} />.
            </span>
          </div>
          {cr.canEdit ? (
            <button type="button" className="btn btn-ghost btn-xs" disabled={busy === "disarm"} onClick={() => void disarm()}>
              {busy === "disarm" ? "Turning off…" : "Turn off"}
            </button>
          ) : (
            <span></span>
          )}
        </div>
      ) : null}
      {cr.canEdit ? (
        <>
          {withMsg ? (
            <div className="merge-msg">
              <div className="field">
                <label htmlFor={`mg-title${at}`}>Commit title</label>
                <input
                  id={`mg-title${at}`}
                  className="inp"
                  value={title}
                  onChange={(e) => {
                    setTitle(e.target.value);
                    setTouched(true);
                  }}
                />
              </div>
              <div className="field">
                <label htmlFor={`mg-msg${at}`}>Commit message</label>
                <textarea
                  id={`mg-msg${at}`}
                  className="ta"
                  value={message}
                  onChange={(e) => {
                    setMessage(e.target.value);
                    setTouched(true);
                  }}
                />
              </div>
            </div>
          ) : null}
          <div className="merge-acts">
            <div className="btn-group">
              <button className="btn btn-accent btn-s" data-merge="" disabled={!canMerge || !!busy} onClick={() => void merge()}>
                <Icon id="i-merge" />
                <span>{busy === "merge" ? "Merging…" : METHOD_LABEL[method]}</span>
              </button>
              <div className="dd">
                <button
                  className="btn btn-accent btn-s"
                  data-dd={`m-merge${at}`}
                  aria-label="Merge method"
                  aria-expanded="false"
                  style={{ marginLeft: "-1px", padding: "0 8px" }}
                  disabled={!!busy}
                >
                  <Icon id="d-chev-d" />
                </button>
                <div className="menu left" id={`m-merge${at}`} hidden>
                  {METHODS.map(([k, hint]) => (
                    <button key={k} type="button" className="mi" aria-current={method === k || undefined} onClick={() => pickMethod(k)}>
                      <span>
                        {METHOD_LABEL[k]}
                        <small>{hint}</small>
                      </span>
                    </button>
                  ))}
                </div>
              </div>
            </div>
            {p.autoMergeKnown && !p.autoMerge ? (
              <button type="button" className="btn btn-ghost btn-s" disabled={!!busy} onClick={() => void arm()} title="Merge by itself once it’s ready: not a draft, merging cleanly, and passing the branch rules’ checks">
                <Icon id="d-clock" />
                {busy === "arm" ? "Arming…" : "Merge when ready"}
              </button>
            ) : null}
            <label className="check" style={{ fontSize: "13.5px" }}>
              <input type="checkbox" checked={deleteBranch} onChange={(e) => setDeleteBranch(e.target.checked)} />
              Delete <code>{cr.headRef}</code> after merge
            </label>
            {method !== "rebase" ? (
              <button type="button" className="lnk" style={{ fontSize: "13px", color: "var(--muted)" }} onClick={() => setEditMsg((v) => !v)} aria-expanded={editMsg}>
                {editMsg ? "Use the default message" : "Edit commit message"}
              </button>
            ) : (
              <span className="why">Each commit keeps its own message.</span>
            )}
            <span className="why">
              {blockers.length ? (
                <>
                  <b>Blocked:</b> {blockers.join(", ")}
                </>
              ) : m?.state === "unknown" || !m ? (
                "Waiting for the merge check"
              ) : (
                <>Ready to merge {sha7(cr.headSha)}</>
              )}
            </span>
          </div>
        </>
      ) : (
        <div className="merge-acts">
          <span className="why">Only people who can write to this repository can merge it.</span>
        </div>
      )}
    </div>
  );
}
