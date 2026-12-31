"use client";
// One conversation thread: its comments, replies, edits, deletes and resolving, in the design's
// comment card (.cmt). Used in the conversation and, for inline threads, under the diff line.
// Every change refreshes the server-rendered page, so what shows is what the server holds.
import { useRouter } from "next/navigation";
import { useState } from "react";
import { Icon } from "@/module/app/components/Icon";
import { When } from "../components/When";
import { exact } from "../format";
import type { Comment, Thread } from "../types";
import { Initial } from "../components/Avatar";
import { Markdown } from "../components/Markdown";
import { crParams, useCr } from "./CrContext";
import { api, messageOf, send } from "./mutate";

function CommentBody({ c, isFirst, threadAuthor }: { c: Comment; isFirst: boolean; threadAuthor?: string | null }) {
  const cr = useCr();
  const router = useRouter();
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(c.body);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const mine = !!c.author && c.author === cr.me;

  const save = async () => {
    setBusy(true);
    setErr(null);
    try {
      await send((headers) => api().PATCH("/api/v1/repos/{owner}/{repo}/crs/{number}/comments/{id}", { params: { path: { ...crParams(cr).path, id: c.id } }, headers, body: { body: text } }));
      setEditing(false);
      router.refresh();
    } catch (e) {
      setErr(messageOf(e));
    } finally {
      setBusy(false);
    }
  };
  const remove = async () => {
    if (!confirm("Delete this comment? Its place in the thread stays.")) return;
    setBusy(true);
    setErr(null);
    try {
      await send((headers) => api().DELETE("/api/v1/repos/{owner}/{repo}/crs/{number}/comments/{id}", { params: { path: { ...crParams(cr).path, id: c.id } }, headers }));
      router.refresh();
    } catch (e) {
      setErr(messageOf(e));
      setBusy(false);
    }
  };

  return (
    <div className={isFirst ? undefined : "cmt-reply"} id={`c-${c.id}`}>
      <div className="cmt-h">
        <Initial name={c.author} size={20} />
        <b>{c.author ?? "someone"}</b>
        <span className="when">
          {isFirst ? "commented" : "replied"} <When at={c.created_at} />
        </span>
        {c.author && c.author === cr.author ? <span className="lb">Author</span> : null}
        {!isFirst && c.author && c.author === threadAuthor && c.author !== cr.author ? <span className="lb">Started this</span> : null}
        {c.edited_at ? (
          <span className="when" title={`Edited ${exact(c.edited_at)}`}>
            · edited
          </span>
        ) : null}
        {!c.deleted && (mine || cr.isAdmin) ? (
          <div className="r">
            {mine ? (
              <button type="button" className="btn btn-ghost btn-xs" onClick={() => setEditing((v) => !v)} disabled={busy}>
                {editing ? "Cancel" : "Edit"}
              </button>
            ) : null}
            <button type="button" className="icon-btn sm" aria-label="Delete comment" title="Delete comment" onClick={() => void remove()} disabled={busy}>
              <Icon id="d-trash" />
            </button>
          </div>
        ) : null}
      </div>
      {editing ? (
        <div className="cmt-edit">
          <textarea className="ta" value={text} onChange={(e) => setText(e.target.value)} aria-label="Edit comment" />
          {err ? <span className="err-t">{err}</span> : null}
          <div style={{ display: "flex", gap: "8px", justifyContent: "flex-end" }}>
            <button type="button" className="btn btn-ghost btn-xs" onClick={() => setEditing(false)}>
              Cancel
            </button>
            <button type="button" className="btn btn-dark btn-xs" disabled={busy || !text.trim()} onClick={() => void save()}>
              {busy ? "Saving…" : "Save"}
            </button>
          </div>
        </div>
      ) : (
        <div className="cmt-b">
          {c.deleted ? <p className="muted">This comment was deleted.</p> : <Markdown text={c.body} empty="" />}
          {err ? <p className="err-t">{err}</p> : null}
        </div>
      )}
    </div>
  );
}

type Props = { thread: Thread; showAnchor?: boolean };

export function ThreadCard({ thread, showAnchor = true }: Props) {
  const cr = useCr();
  const router = useRouter();
  const [open, setOpen] = useState(!thread.resolved);
  const [reply, setReply] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const first = thread.comments[0];
  const threadAuthor = first?.author ?? null;
  const mayResolve = cr.canEdit || (!!cr.me && (cr.me === threadAuthor || cr.me === cr.author));

  const act = async (what: "reply" | "resolve" | "unresolve") => {
    setBusy(true);
    setErr(null);
    try {
      const path = { ...crParams(cr).path, id: thread.id };
      if (what === "reply") {
        await send((headers) => api().POST("/api/v1/repos/{owner}/{repo}/crs/{number}/comments/{id}/replies", { params: { path }, headers, body: { body: reply } }));
        setReply("");
      } else if (what === "resolve") {
        await send((headers) => api().POST("/api/v1/repos/{owner}/{repo}/crs/{number}/comments/{id}/resolve", { params: { path }, headers }));
        setOpen(false);
      } else {
        await send((headers) => api().POST("/api/v1/repos/{owner}/{repo}/crs/{number}/comments/{id}/unresolve", { params: { path }, headers }));
        setOpen(true);
      }
      router.refresh();
    } catch (e) {
      setErr(messageOf(e));
    } finally {
      setBusy(false);
    }
  };

  const a = thread.anchor;
  const where = a ? `${a.path}:${a.line}${a.end_line && a.end_line !== a.line ? `-${a.end_line}` : ""}` : null;
  const now = thread.position ? `${thread.position.path}:${thread.position.line}` : null;

  return (
    <div className={`cmt${thread.resolved ? " resolved-t" : ""}`} id={`t-${thread.id}`}>
      {showAnchor && a ? (
        <div className="cmt-anchor">
          <Icon id="d-file" />
          <code>{where}</code>
          <span>
            {a.side === "old" ? "old side, " : ""}revision {a.revision}
          </span>
          {thread.outdated ? <span className="lb">Outdated</span> : now && now !== where ? <span>now at {now}</span> : null}
          {thread.resolved ? <span className="lb">Resolved{thread.resolved_by ? ` by ${thread.resolved_by}` : ""}</span> : null}
          {!thread.outdated && thread.position ? (
            <a href={`#files:${encodeURIComponent(thread.position.path)}:${thread.position.line}`} style={{ marginLeft: "auto", fontWeight: 500 }}>
              View in diff
            </a>
          ) : null}
        </div>
      ) : null}
      {thread.resolved && !open ? (
        <div className="cmt-f">
          <span className="muted" style={{ fontSize: "13px" }}>
            Resolved{thread.resolved_by ? ` by ${thread.resolved_by}` : ""}. {thread.comments.length} comment{thread.comments.length === 1 ? "" : "s"}.
          </span>
          <div className="r">
            <button type="button" className="btn btn-ghost btn-xs" onClick={() => setOpen(true)}>
              Show
            </button>
          </div>
        </div>
      ) : (
        <>
          {thread.comments.map((c, i) => (
            <CommentBody key={c.id} c={c} isFirst={i === 0} threadAuthor={threadAuthor} />
          ))}
          <form
            className="cmt-f"
            onSubmit={(e) => {
              e.preventDefault();
              if (reply.trim()) void act("reply");
            }}
          >
            <input className="inp" value={reply} onChange={(e) => setReply(e.target.value)} placeholder="Reply…" aria-label="Reply" />
            <div className="r">
              {reply.trim() ? (
                <button className="btn btn-dark btn-xs" disabled={busy}>
                  {busy ? "Sending…" : "Reply"}
                </button>
              ) : null}
              {mayResolve ? (
                thread.resolved ? (
                  <button type="button" className="btn btn-ghost btn-xs" disabled={busy} onClick={() => void act("unresolve")}>
                    Unresolve
                  </button>
                ) : (
                  <button type="button" className="btn btn-ghost btn-xs" disabled={busy} onClick={() => void act("resolve")}>
                    <Icon id="d-ok" />
                    Resolve
                  </button>
                )
              ) : null}
              {thread.resolved ? (
                <button type="button" className="btn btn-ghost btn-xs" onClick={() => setOpen(false)}>
                  Hide
                </button>
              ) : null}
            </div>
          </form>
          {err ? (
            <div className="cr-err" role="alert" style={{ borderRadius: 0 }}>
              <Icon id="d-fail" />
              <span>{err}</span>
            </div>
          ) : null}
        </>
      )}
    </div>
  );
}
