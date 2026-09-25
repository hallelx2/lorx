"use client";
// The comment box at the end of the conversation (the design's .composer): a general comment,
// with Write and Preview, and closing (with an optional reason, which the timeline shows) or
// reopening the request.
import { usePathname, useRouter } from "next/navigation";
import { useState } from "react";
import { Icon } from "@/module/app/components/Icon";
import { Initial } from "../components/Avatar";
import { Markdown } from "../components/Markdown";
import { crParams, useCr } from "./CrContext";
import { api, messageOf, send } from "./mutate";

export function Composer() {
  const cr = useCr();
  const router = useRouter();
  const here = usePathname();
  const [text, setText] = useState("");
  const [preview, setPreview] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const open = cr.state === "open" || cr.state === "draft";

  const act = async (what: "comment" | "close" | "reopen") => {
    setBusy(what);
    setErr(null);
    try {
      if (what === "comment" || (what === "close" && text.trim())) {
        // Closing with words: they are the reason the timeline shows, and a comment as well.
        await send((headers) => api().POST("/api/v1/repos/{owner}/{repo}/crs/{number}/comments", { params: crParams(cr), headers, body: { body: text } }));
      }
      if (what === "close") {
        const reason = text.trim().split("\n")[0].slice(0, 200) || null;
        await send((headers) => api().POST("/api/v1/repos/{owner}/{repo}/crs/{number}/close", { params: crParams(cr), headers, body: { reason } }));
      }
      if (what === "reopen") await send((headers) => api().POST("/api/v1/repos/{owner}/{repo}/crs/{number}/reopen", { params: crParams(cr), headers }));
      setText("");
      setPreview(false);
      router.refresh();
    } catch (e) {
      setErr(messageOf(e));
    } finally {
      setBusy(null);
    }
  };

  if (!cr.me) {
    // A visitor reading a public repository: signing in comes back here.
    return (
      <p style={{ marginTop: "16px", color: "var(--muted)" }}>
        <a href={`/register?return=${encodeURIComponent(here)}#signin`}>Sign in</a> to comment.
      </p>
    );
  }
  return (
    <div className="tl-item" style={{ marginTop: "12px" }}>
      <div className="tl-av">
        <Initial name={cr.me} size={32} ring />
      </div>
      <form
        className="composer"
        data-composer=""
        onSubmit={(e) => {
          e.preventDefault();
          if (text.trim()) void act("comment");
        }}
      >
        <div className="ctabs" role="tablist">
          <button type="button" role="tab" aria-selected={!preview} onClick={() => setPreview(false)}>
            Write
          </button>
          <button type="button" role="tab" aria-selected={preview} onClick={() => setPreview(true)}>
            Preview
          </button>
        </div>
        <label htmlFor="cmt" className="sr-only">
          Comment
        </label>
        {preview ? (
          <div className="cmt-b" style={{ minHeight: "110px" }}>
            <Markdown text={text} empty="Nothing to preview." />
          </div>
        ) : (
          <textarea
            id="cmt"
            placeholder="Leave a comment. Markdown works."
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if ((e.metaKey || e.ctrlKey) && e.key === "Enter" && text.trim()) void act("comment");
            }}
          />
        )}
        {err ? (
          <div className="cr-err" role="alert" style={{ margin: "0 12px" }}>
            <Icon id="d-fail" />
            <span>{err}</span>
          </div>
        ) : null}
        <div className="cf">
          Markdown works. Ctrl+Enter sends.
          <div className="r">
            {cr.canEdit ? (
              open ? (
                <button type="button" className="btn btn-ghost btn-xs" data-close-cr="" disabled={!!busy} onClick={() => void act("close")} title={text.trim() ? "Close, with this comment as the reason" : "Close without merging"}>
                  {busy === "close" ? "Closing…" : text.trim() ? "Close with comment" : "Close change request"}
                </button>
              ) : cr.state === "closed" ? (
                <button type="button" className="btn btn-ghost btn-xs" disabled={!!busy} onClick={() => void act("reopen")}>
                  {busy === "reopen" ? "Reopening…" : "Reopen"}
                </button>
              ) : null
            ) : null}
            <button className="btn btn-dark btn-xs" disabled={!!busy || !text.trim()}>
              {busy === "comment" ? "Commenting…" : "Comment"}
            </button>
          </div>
        </div>
      </form>
    </div>
  );
}
