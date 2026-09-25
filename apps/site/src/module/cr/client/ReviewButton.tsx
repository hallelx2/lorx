"use client";
// "Review changes": approve, request changes or comment on the latest revision, with a summary
// and the inline comments drafted in the diff, all sent together (POST …/reviews). The
// request's author may only comment, and a merged or closed request takes comments, not
// verdicts: the choices say so rather than letting the server refuse.
import { useRouter } from "next/navigation";
import { useEffect, useRef, useState } from "react";
import { Icon } from "@/module/app/components/Icon";
import { crParams, useCr } from "./CrContext";
import { api, messageOf, send } from "./mutate";

const VERDICTS = [
  ["comment", "Comment", "Feedback without a decision."],
  ["approve", "Approve", "You’re happy for this to merge."],
  ["request_changes", "Request changes", "It needs changes before it merges."],
] as const;

const OPEN = "lorx:review";

/** Opens the page's one ReviewDialog. */
export function ReviewButton({ style, className = "btn btn-dark btn-xs" }: { style?: React.CSSProperties; className?: string }) {
  const cr = useCr();
  // Reviewing needs a signed-in viewer.
  if (!cr.me) return null;
  return (
    <button type="button" className={className} style={style} onClick={() => window.dispatchEvent(new Event(OPEN))}>
      Review changes
      {cr.pending.length ? <span className="pending-n" title={`${cr.pending.length} pending inline comment(s)`}>{cr.pending.length}</span> : null}
    </button>
  );
}

/** Mounted once per change request page; every ReviewButton opens it. */
export function ReviewDialog() {
  const cr = useCr();
  const router = useRouter();
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const open = () => ref.current?.showModal();
    window.addEventListener(OPEN, open);
    return () => window.removeEventListener(OPEN, open);
  }, []);
  const isAuthor = !!cr.author && cr.author === cr.me;
  const closed = cr.state === "merged" || cr.state === "closed";
  const [verdict, setVerdict] = useState<(typeof VERDICTS)[number][0]>("comment");
  const [body, setBody] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  const submit = async () => {
    if (verdict !== "approve" && !body.trim() && !cr.pending.length) {
      setErr(verdict === "comment" ? "Write a comment, or add inline comments in the diff." : "Say what needs to change.");
      return;
    }
    setBusy(true);
    setErr(null);
    try {
      await send((headers) =>
        api().POST("/api/v1/repos/{owner}/{repo}/crs/{number}/reviews", {
          params: crParams(cr),
          headers,
          body: { verdict, body, comments: cr.pending.map((p) => ({ body: p.body, anchor: p.anchor })) },
        }),
      );
      cr.clearPending();
      setBody("");
      setVerdict("comment");
      ref.current?.close();
      router.refresh();
    } catch (e) {
      setErr(messageOf(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <dialog className="modal" ref={ref} aria-labelledby="rv-h">
        <form
          className="rv-form"
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <div className="modal-h">
            <h2 id="rv-h">Review revision {cr.latestRevision}</h2>
            <button type="button" className="icon-btn sm" aria-label="Close" onClick={() => ref.current?.close()}>
              <Icon id="d-x" />
            </button>
          </div>
          <div className="modal-b">
            <textarea className="ta" value={body} onChange={(e) => setBody(e.target.value)} placeholder="Summary. Markdown works." aria-label="Review summary" />
            {cr.pending.length ? (
              <p className="muted" style={{ fontSize: "13px" }}>
                {cr.pending.length} inline comment{cr.pending.length === 1 ? "" : "s"} from the diff go{cr.pending.length === 1 ? "es" : ""} with it.
              </p>
            ) : null}
            <div style={{ display: "grid", gap: "8px" }}>
              {VERDICTS.map(([v, label, hint]) => {
                const off = v !== "comment" && (isAuthor || closed);
                return (
                  <label className="opt" key={v} aria-disabled={off || undefined}>
                    <input type="radio" name="verdict" value={v} checked={verdict === v} disabled={off} onChange={() => setVerdict(v)} />
                    <span>
                      {label}
                      <small>{off ? (isAuthor ? "You opened this change request, so you can comment on it but not approve it or request changes." : "It is already " + cr.state + ": only comments now.") : hint}</small>
                    </span>
                  </label>
                );
              })}
            </div>
            {err ? <span className="err-t">{err}</span> : null}
          </div>
          <div className="modal-f">
            <button type="button" className="btn btn-ghost btn-s" onClick={() => ref.current?.close()}>
              Cancel
            </button>
            <button className="btn btn-dark btn-s" disabled={busy}>
              {busy ? "Submitting…" : "Submit review"}
            </button>
          </div>
        </form>
      </dialog>
    </>
  );
}
