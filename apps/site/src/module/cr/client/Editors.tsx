"use client";
// Editing the request itself (PATCH …/crs/{n}): its title in the header, its description in
// the first card, its base branch and its draft state in the sidebar. Each saves on its own
// and refreshes the page from the server.
import { useRouter } from "next/navigation";
import { useState } from "react";
import { Icon } from "@/module/app/components/Icon";
import type { components } from "@lorx/api";
import { Markdown } from "../components/Markdown";
import { crParams, useCr } from "./CrContext";
import { api, messageOf, send } from "./mutate";

type Edit = components["schemas"]["EditCrRequest"];

function usePatch() {
  const cr = useCr();
  const router = useRouter();
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const patch = async (body: Edit) => {
    setBusy(true);
    setErr(null);
    try {
      await send((headers) => api().PATCH("/api/v1/repos/{owner}/{repo}/crs/{number}", { params: crParams(cr), headers, body }));
      router.refresh();
      return true;
    } catch (e) {
      setErr(messageOf(e));
      return false;
    } finally {
      setBusy(false);
    }
  };
  return { patch, busy, err, setErr };
}

/** The page head: the title, edited in place, with the state and branches under it. */
export function TitleEditor({ eyebrow, sub, children }: { eyebrow: React.ReactNode; sub: React.ReactNode; children: React.ReactNode }) {
  const cr = useCr();
  const { patch, busy, err } = usePatch();
  const [editing, setEditing] = useState(false);
  const [title, setTitle] = useState(cr.title);
  const save = async () => {
    if (!title.trim() || title.trim() === cr.title) return setEditing(false);
    if (await patch({ title: title.trim() })) setEditing(false);
  };
  return (
    <div className="ph" data-od-id="cr-header">
      <div style={{ flex: "1 1 420px", minWidth: 0 }}>
      <p className="eyebrow">{eyebrow}</p>
      <h1 data-title-h="">
        {editing ? (
          <span data-title="">
            <input
              value={title}
              autoFocus
              aria-label="Title"
              onChange={(e) => setTitle(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void save();
                if (e.key === "Escape") setEditing(false);
              }}
            />
          </span>
        ) : (
          <span data-title="">{cr.title}</span>
        )}
        {err ? (
          <span className="err-t" style={{ display: "block", fontSize: "13px", fontWeight: 400 }}>
            {err}
          </span>
        ) : null}
      </h1>
      <div className="sub">{sub}</div>
      </div>
      <div className="acts">
        {cr.canEdit ? (
          editing ? (
            <>
              <button className="btn btn-ghost btn-s" onClick={() => setEditing(false)}>
                Cancel
              </button>
              <button className="btn btn-dark btn-s" disabled={busy} onClick={() => void save()}>
                {busy ? "Saving…" : "Save"}
              </button>
            </>
          ) : (
            <button
              className="btn btn-ghost btn-s"
              data-edit-title=""
              onClick={() => {
                setTitle(cr.title);
                setEditing(true);
              }}
            >
              Edit
            </button>
          )
        ) : null}
        {children}
      </div>
    </div>
  );
}

export function BodyEditor({ header }: { header: React.ReactNode }) {
  const cr = useCr();
  const { patch, busy, err } = usePatch();
  const [editing, setEditing] = useState(false);
  const [body, setBody] = useState(cr.body);
  return (
    <div className="cmt">
      <div className="cmt-h">
        {header}
        {cr.canEdit && !editing ? (
          <div className="r">
            <button
              type="button"
              className="btn btn-ghost btn-xs"
              onClick={() => {
                setBody(cr.body);
                setEditing(true);
              }}
            >
              Edit
            </button>
          </div>
        ) : null}
      </div>
      {editing ? (
        <div className="cmt-edit">
          <textarea className="ta" style={{ minHeight: "160px" }} value={body} onChange={(e) => setBody(e.target.value)} aria-label="Description" />
          {err ? <span className="err-t">{err}</span> : null}
          <div style={{ display: "flex", gap: "8px", justifyContent: "flex-end" }}>
            <button type="button" className="btn btn-ghost btn-xs" onClick={() => setEditing(false)}>
              Cancel
            </button>
            <button type="button" className="btn btn-dark btn-xs" disabled={busy} onClick={async () => (await patch({ body })) && setEditing(false)}>
              {busy ? "Saving…" : "Save"}
            </button>
          </div>
        </div>
      ) : (
        <div className="cmt-b">
          <Markdown text={cr.body} />
        </div>
      )}
    </div>
  );
}

export function BaseEditor({ branches }: { branches: string[] }) {
  const cr = useCr();
  const { patch, busy, err } = usePatch();
  const [editing, setEditing] = useState(false);
  const [base, setBase] = useState(cr.baseRef);
  const open = cr.state === "open" || cr.state === "draft";
  return (
    <section>
      <h3>
        Base branch
        {cr.canEdit && open && !editing ? (
          <button aria-label="Change the base branch" onClick={() => setEditing(true)}>
            <Icon id="d-gear" />
          </button>
        ) : null}
      </h3>
      {editing ? (
        <div style={{ display: "grid", gap: "8px" }}>
          <select className="sel" value={base} onChange={(e) => setBase(e.target.value)} aria-label="Base branch">
            {branches
              .filter((b) => b !== cr.headRef)
              .map((b) => (
                <option key={b} value={b}>
                  {b}
                </option>
              ))}
          </select>
          {err ? <span className="err-t">{err}</span> : null}
          <div style={{ display: "flex", gap: "8px" }}>
            <button className="btn btn-ghost btn-xs" onClick={() => setEditing(false)}>
              Cancel
            </button>
            <button className="btn btn-dark btn-xs" disabled={busy || base === cr.baseRef} onClick={async () => (await patch({ base })) && setEditing(false)}>
              {busy ? "Changing…" : "Change base"}
            </button>
          </div>
        </div>
      ) : (
        <ul>
          <li>
            <Icon id="i-branch" />
            {/* The base keeps its width; a long head branch wraps instead of squeezing it. */}
            <code style={{ fontSize: "12.5px", flex: "none", whiteSpace: "nowrap" }}>{cr.baseRef}</code>
            <span className="muted" style={{ flex: "none" }}>
              ←
            </span>
            <code style={{ fontSize: "12.5px", minWidth: 0, overflowWrap: "anywhere" }}>{cr.headRef}</code>
          </li>
        </ul>
      )}
    </section>
  );
}

export function DraftToggle() {
  const cr = useCr();
  const { patch, busy, err } = usePatch();
  if (!cr.canEdit || (cr.state !== "open" && cr.state !== "draft")) return null;
  const draft = cr.state === "draft";
  return (
    <section>
      <h3>Status</h3>
      <p className="muted" style={{ fontSize: "13px", marginBottom: "8px" }}>
        {draft ? "A draft: it can’t merge, and reviewers know it isn’t finished." : "Ready for review."}
      </p>
      <button className="btn btn-ghost btn-xs" style={{ width: "100%" }} disabled={busy} onClick={() => void patch({ draft: !draft })}>
        {busy ? "Saving…" : draft ? "Ready for review" : "Convert to draft"}
      </button>
      {err ? <p className="err-t">{err}</p> : null}
    </section>
  );
}
