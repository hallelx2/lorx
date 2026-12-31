"use client";
// The "Files changed" tab: the design's diff (.diff, .diff-b tables, the file list and the
// viewed progress bar) drawn from GET …/crs/{n}/files. Unified or split; files fold; a file
// whose hunks were left out (too long to send inline) loads on demand with ?file=. Clicking a
// line number starts a comment on that line (shift-click another to take a range), posted at
// once or kept for the review. Inline threads sit under the lines they are on now.
// "Viewed" is personal and kept in this browser per file version (the API has no viewed-files
// endpoint yet).
import { useRouter } from "next/navigation";
import { Fragment, useCallback, useEffect, useMemo, useState } from "react";
import { Icon } from "@/module/app/components/Icon";
import { blobPath } from "@/lib/paths";
import type { DiffFile, DiffHunk, DiffLine, Thread } from "../types";
import { crParams, useCr } from "./CrContext";
import { ThreadCard } from "./ThreadCard";
import { api, messageOf, send } from "./mutate";

type Side = "new" | "old";
type Target = { file: number; side: Side; line: number; end: number };

type Props = {
  files: DiffFile[];
  truncated: boolean;
  additions: number;
  deletions: number;
  /** The revision shown; null when showing changes between two revisions. */
  revision: number | null;
  sinceRevision?: number;
  /** The head these files are at (for "view file" links and the viewed marks). */
  toSha: string;
  threads: Thread[];
  /** Inline threads and new comments only make sense on the latest revision's lines. */
  commentable: boolean;
  scope: React.ReactNode;
  /** Beside the diff: the merge box and what the review found. */
  side?: React.ReactNode;
};

const add = { color: "oklch(0.55 0.15 152)" };

function lineNo(l: DiffLine, side: Side) {
  return side === "new" ? l.new : l.old;
}

function Row({ l, fi, onPick, commentable, selected }: { l: DiffLine; fi: number; onPick: (side: Side, line: number, extend: boolean) => void; commentable: boolean; selected: boolean }) {
  const cls = l.kind === "add" ? "add" : l.kind === "del" ? "del" : "ctx";
  const side: Side = l.kind === "del" ? "old" : "new";
  const n = lineNo(l, side);
  const pick = (e: React.MouseEvent) => commentable && n != null && onPick(side, n, e.shiftKey);
  return (
    <tr className={cls} id={n != null ? `d${fi}-${side === "new" ? "N" : "O"}${n}` : undefined} style={selected ? { outline: "1.5px solid var(--fg)", outlineOffset: "-1.5px" } : undefined}>
      <td className={`n${commentable && l.old != null && l.kind === "del" ? " cmtable" : ""}`} onClick={l.kind === "del" ? pick : undefined} title={commentable && l.kind === "del" ? "Comment on this line" : undefined}>
        {l.old ?? ""}
      </td>
      <td className={`n${commentable && l.new != null ? " cmtable" : ""}`} onClick={l.kind !== "del" ? pick : undefined} title={commentable && l.kind !== "del" ? "Comment on this line" : undefined}>
        {l.new ?? ""}
      </td>
      <td className="m">{l.kind === "add" ? "+" : l.kind === "del" ? "-" : " "}</td>
      <td>
        {l.text || " "}
        {l.no_newline ? <span className="muted"> ⏎̸</span> : null}
      </td>
    </tr>
  );
}

/** Split view: each run of removed lines beside the run of added lines that follows it. */
function splitPairs(h: DiffHunk): [DiffLine | null, DiffLine | null][] {
  const out: [DiffLine | null, DiffLine | null][] = [];
  const L = h.lines;
  let i = 0;
  while (i < L.length) {
    if (L[i].kind === "ctx") {
      out.push([L[i], L[i]]);
      i++;
      continue;
    }
    const dels: DiffLine[] = [];
    const adds: DiffLine[] = [];
    while (i < L.length && L[i].kind === "del") dels.push(L[i++]);
    while (i < L.length && L[i].kind === "add") adds.push(L[i++]);
    for (let k = 0; k < Math.max(dels.length, adds.length); k++) out.push([dels[k] ?? null, adds[k] ?? null]);
  }
  return out;
}

function InlineForm({ target, path, onDone, revision }: { target: Target; path: string; onDone: () => void; revision: number }) {
  const cr = useCr();
  const router = useRouter();
  const [body, setBody] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const anchor = { path, line: target.line, end_line: target.end !== target.line ? target.end : undefined, side: target.side, revision };
  const post = async () => {
    setBusy(true);
    setErr(null);
    try {
      await send((headers) => api().POST("/api/v1/repos/{owner}/{repo}/crs/{number}/comments", { params: crParams(cr), headers, body: { body, anchor } }));
      onDone();
      router.refresh();
    } catch (e) {
      setErr(messageOf(e));
      setBusy(false);
    }
  };
  return (
    <div className="inline-form">
      <div className="muted" style={{ fontSize: "12.5px" }}>
        Comment on {target.side === "old" ? "the old side, " : ""}line{target.end !== target.line ? `s ${target.line} to ${target.end}` : ` ${target.line}`}. Shift-click another line number for a range.
      </div>
      <textarea className="ta" autoFocus value={body} onChange={(e) => setBody(e.target.value)} placeholder="Leave a comment. Markdown works." aria-label="Inline comment" />
      {err ? <span className="err-t">{err}</span> : null}
      <div className="r">
        <button type="button" className="btn btn-ghost btn-xs" onClick={onDone}>
          Cancel
        </button>
        <button
          type="button"
          className="btn btn-ghost btn-xs"
          disabled={!body.trim() || busy}
          onClick={() => {
            cr.addPending({ body, anchor });
            onDone();
          }}
        >
          Add to review
        </button>
        <button type="button" className="btn btn-dark btn-xs" disabled={!body.trim() || busy} onClick={() => void post()}>
          {busy ? "Posting…" : "Comment now"}
        </button>
      </div>
    </div>
  );
}

export function DiffView({ files: initial, truncated, additions, deletions, revision, sinceRevision, toSha, threads, commentable, scope, side }: Props) {
  const cr = useCr();
  const [mode, setMode] = useState<"unified" | "split">("unified");
  const [files, setFiles] = useState(initial);
  const [loading, setLoading] = useState<Record<string, string | true>>({});
  const [folded, setFolded] = useState<Record<string, boolean>>({});
  const [viewed, setViewed] = useState<Record<string, boolean>>({});
  const [target, setTarget] = useState<Target | null>(null);
  useEffect(() => setFiles(initial), [initial]);

  const viewKey = useCallback((f: DiffFile) => `lorx-viewed:${cr.owner}/${cr.repo}#${cr.n}:${toSha}:${f.path}`, [cr.owner, cr.repo, cr.n, toSha]);
  useEffect(() => {
    const v: Record<string, boolean> = {};
    try {
      for (const f of initial) if (localStorage.getItem(viewKey(f))) v[f.path] = true;
    } catch {}
    setViewed(v);
    setFolded(v);
  }, [initial, viewKey]);

  const setView = (f: DiffFile, on: boolean) => {
    setViewed((x) => ({ ...x, [f.path]: on }));
    setFolded((x) => ({ ...x, [f.path]: on }));
    try {
      if (on) localStorage.setItem(viewKey(f), "1");
      else localStorage.removeItem(viewKey(f));
    } catch {}
  };

  // #files:<path>:<line> scrolls to that line (links from inline threads in the conversation).
  useEffect(() => {
    const go = () => {
      const m = decodeURIComponent(location.hash).match(/^#files:(.+):(\d+)$/);
      if (!m) return;
      const i = files.findIndex((f) => f.path === m[1]);
      if (i < 0) return;
      setFolded((x) => ({ ...x, [files[i].path]: false }));
      requestAnimationFrame(() => document.getElementById(`d${i}-N${m[2]}`)?.scrollIntoView({ block: "center", behavior: "smooth" }));
    };
    go();
    window.addEventListener("hashchange", go);
    return () => window.removeEventListener("hashchange", go);
  }, [files]);

  const loadFile = async (f: DiffFile) => {
    setLoading((x) => ({ ...x, [f.path]: true }));
    try {
      const res = await send(() =>
        api().GET("/api/v1/repos/{owner}/{repo}/crs/{number}/files", {
          params: { ...crParams(cr), query: { file: f.path, revision: sinceRevision ? undefined : (revision ?? undefined), since_revision: sinceRevision } },
        }),
      );
      const full = res.files.find((x) => x.path === f.path);
      if (full) setFiles((all) => all.map((x) => (x.path === f.path ? full : x)));
      setLoading((x) => {
        const { [f.path]: _, ...rest } = x;
        return full?.hunks_omitted ? { ...rest, [f.path]: "This file’s diff is too long to show here. Check it out locally to read it." } : rest;
      });
    } catch (e) {
      setLoading((x) => ({ ...x, [f.path]: messageOf(e) }));
    }
  };

  const threadsAt = useMemo(() => {
    const m = new Map<string, Thread[]>();
    if (!commentable) return m;
    for (const t of threads) {
      if (!t.anchor || t.outdated || !t.position) continue;
      const side = t.anchor.side === "old" ? "O" : "N";
      const k = `${t.position.path}\u0000${side}${t.position.end_line || t.position.line}`;
      m.set(k, [...(m.get(k) ?? []), t]);
    }
    return m;
  }, [threads, commentable]);
  const pendingAt = useMemo(() => {
    const m = new Map<string, typeof cr.pending>();
    for (const p of cr.pending) {
      const k = `${p.anchor.path}\u0000${p.anchor.side === "old" ? "O" : "N"}${p.anchor.end_line || p.anchor.line}`;
      m.set(k, [...(m.get(k) ?? []), p]);
    }
    return m;
  }, [cr]);

  const pick = (fi: number) => (side: Side, line: number, extend: boolean) => {
    if (extend && target && target.file === fi && target.side === side) {
      setTarget({ ...target, line: Math.min(target.line, line), end: Math.max(target.line, line) });
    } else setTarget({ file: fi, side, line, end: line });
  };

  const notes = (f: DiffFile, fi: number, side: Side, n: number | null | undefined, span: number) => {
    if (n == null) return null;
    const k = `${f.path}\u0000${side === "new" ? "N" : "O"}${n}`;
    const ts = threadsAt.get(k) ?? [];
    const ps = pendingAt.get(k) ?? [];
    const here = target && target.file === fi && target.side === side && target.end === n;
    if (!ts.length && !ps.length && !here) return null;
    return (
      <tr className="diff-note">
        <td colSpan={span}>
          <div className="thread-in">
            {ts.map((t) => (
              <ThreadCard key={t.id} thread={t} showAnchor={false} />
            ))}
            {ps.map((p) => (
              <div className="cmt" key={p.key}>
                <div className="cmt-h">
                  <span className="lb">Pending</span>
                  <b>{cr.me}</b> <span className="when">goes out with your review</span>
                  <div className="r">
                    <button type="button" className="btn btn-ghost btn-xs" onClick={() => cr.removePending(p.key)}>
                      Discard
                    </button>
                  </div>
                </div>
                <div className="cmt-b" style={{ whiteSpace: "pre-wrap" }}>
                  {p.body}
                </div>
              </div>
            ))}
            {here && revision != null ? <InlineForm target={target} path={f.path} revision={revision} onDone={() => setTarget(null)} /> : null}
          </div>
        </td>
      </tr>
    );
  };

  const selected = (fi: number, l: DiffLine) => {
    if (!target || target.file !== fi) return false;
    const side: Side = l.kind === "del" ? "old" : "new";
    if (side !== target.side) return false;
    const n = lineNo(l, side);
    return n != null && n >= target.line && n <= target.end;
  };

  const nViewed = files.filter((f) => viewed[f.path]).length;

  return (
    <>
      <div className="files-bar">
        <span>
          {files.length} file{files.length === 1 ? "" : "s"}
          {truncated ? "+" : ""}, <b style={add}>+{additions}</b> <b className="bad-t">−{deletions}</b>
        </span>
        <div className="seg2" role="tablist" data-diffmode="">
          <button role="tab" aria-selected={mode === "unified"} onClick={() => setMode("unified")}>
            Unified
          </button>
          <button role="tab" aria-selected={mode === "split"} onClick={() => setMode("split")}>
            Split
          </button>
        </div>
        {scope}
        <div className="r">
          <span className="progress-v">
            <i>
              <b style={{ width: files.length ? `${(nViewed / files.length) * 100}%` : 0 }}></b>
            </i>
            <span>
              {nViewed} of {files.length} viewed
            </span>
          </span>
        </div>
      </div>
      {truncated ? <p className="cr-note" style={{ marginBottom: "14px" }}>More files changed than can be listed here (over 3,000). Check the branch out to see them all.</p> : null}
      {!files.length ? (
        <div className="box">
          <div className="empty">
            <b>No changes</b>
            {sinceRevision ? "Nothing changed between these revisions." : "The head has no changes against its base."}
          </div>
        </div>
      ) : (
        <div className="files-wrap">
          <div style={{ minWidth: 0 }}>
            {files.map((f, fi) => {
              const isFolded = !!folded[f.path];
              const state = loading[f.path];
              return (
                <div className={`panel diff${isFolded ? " folded" : ""}`} id={`f${fi}`} key={f.path}>
                  <div className="diff-h">
                    <button className="fold" aria-expanded={!isFolded} aria-label={isFolded ? "Expand file" : "Collapse file"} onClick={() => setFolded((x) => ({ ...x, [f.path]: !isFolded }))}>
                      <Icon id="d-chev-d" />
                    </button>
                    <span className="fn">
                      {f.old_path && f.old_path !== f.path ? (
                        <>
                          <span className="muted">{f.old_path} → </span>
                          {f.path}
                        </>
                      ) : (
                        f.path
                      )}
                    </span>
                    {f.status !== "modified" ? <span className="lb">{f.status}</span> : null}
                    <span className="ch">
                      {f.large ? (
                        "too large to diff"
                      ) : f.binary ? (
                        "binary"
                      ) : (
                        <>
                          <span style={add}>+{f.additions}</span> <span className="bad-t">−{f.deletions}</span>
                        </>
                      )}
                    </span>
                    <div className="r">
                      <label className="viewed-l">
                        <input type="checkbox" checked={!!viewed[f.path]} onChange={(e) => setView(f, e.target.checked)} />
                        Viewed
                      </label>
                      {f.status !== "deleted" ? (
                        <a className="icon-btn sm" href={blobPath(cr.owner, cr.repo, toSha, f.path)} aria-label="View file" title="View the file at this revision">
                          <Icon id="d-file" />
                        </a>
                      ) : null}
                    </div>
                  </div>
                  <div className="diff-b">
                    <table>
                      <tbody>
                        {f.large || f.binary ? (
                          <tr className="diff-more">
                            <td colSpan={4}>{f.large ? "This file is over 1 MB on one side, too large to diff." : "Binary file: not shown."}</td>
                          </tr>
                        ) : f.hunks_omitted ? (
                          <tr className="diff-more">
                            <td colSpan={4}>
                              {typeof state === "string" ? (
                                <span className="err-t">{state}</span>
                              ) : (
                                <button type="button" className="btn btn-ghost btn-xs" disabled={state === true} onClick={() => void loadFile(f)}>
                                  {state === true ? "Loading…" : "Load diff"}
                                </button>
                              )}
                            </td>
                          </tr>
                        ) : !f.hunks.length ? (
                          <tr className="diff-more">
                            <td colSpan={4}>{f.status === "renamed" ? "Renamed without changes." : "No content changes (the mode changed, or the file is empty)."}</td>
                          </tr>
                        ) : mode === "unified" ? (
                          f.hunks.map((h, hi) => (
                            <Fragment key={hi}>
                              <tr className="hunk">
                                <td className="n"></td>
                                <td className="n"></td>
                                <td className="m"></td>
                                <td>{h.header}</td>
                              </tr>
                              {h.lines.map((l, li) => {
                                const side: Side = l.kind === "del" ? "old" : "new";
                                return (
                                  <Fragment key={li}>
                                    <Row l={l} fi={fi} onPick={pick(fi)} commentable={commentable} selected={selected(fi, l)} />
                                    {notes(f, fi, side, lineNo(l, side), 4)}
                                  </Fragment>
                                );
                              })}
                            </Fragment>
                          ))
                        ) : (
                          f.hunks.map((h, hi) => (
                            <Fragment key={hi}>
                              <tr className="hunk">
                                <td className="n"></td>
                                <td colSpan={3}>{h.header}</td>
                              </tr>
                              {splitPairs(h).map(([d, a], k) => {
                                const cell = (x: DiffLine | null, side: Side) => {
                                  if (!x) return [<td key="n" className="n"></td>, <td key="t" className="se"></td>];
                                  const n = lineNo(x, side);
                                  const cls = x.kind === "del" ? "sd" : x.kind === "add" ? "sa" : "";
                                  return [
                                    <td
                                      key="n"
                                      className={`n${commentable && n != null ? " cmtable" : ""}`}
                                      id={n != null ? `d${fi}-${side === "new" ? "N" : "O"}${n}${x.kind === "ctx" && side === "old" ? "-s" : ""}` : undefined}
                                      onClick={(e) => commentable && n != null && (x.kind !== "ctx" || side === "new") && pick(fi)(x.kind === "del" ? "old" : "new", n, e.shiftKey)}
                                    >
                                      {n ?? ""}
                                    </td>,
                                    <td key="t" className={cls}>
                                      {x.text || " "}
                                    </td>,
                                  ];
                                };
                                const ctx = d && a && d === a;
                                return (
                                  <Fragment key={k}>
                                    <tr className={ctx ? "ctx" : "pair"}>
                                      {cell(d, "old")}
                                      {cell(a, "new")}
                                    </tr>
                                    {d && !ctx ? notes(f, fi, "old", d.old, 4) : null}
                                    {a ? notes(f, fi, "new", a.new, 4) : null}
                                  </Fragment>
                                );
                              })}
                            </Fragment>
                          ))
                        )}
                      </tbody>
                    </table>
                  </div>
                </div>
              );
            })}
          </div>
          <aside className="files-side">
            {side}
          <nav className="panel" aria-label="Changed files">
            <div className="panel-h">
              <h2>Files</h2>
            </div>
            <div className="ftl">
            {files.map((f, i) => (
              <a key={f.path} href={`#f${i}`} className={viewed[f.path] ? "viewed" : undefined} onClick={() => setFolded((x) => ({ ...x, [f.path]: false }))}>
                <Icon id="d-file" />
                <span title={f.path}>{f.path.split("/").pop()}</span>
                <small>
                  <span style={add}>+{f.additions}</span> <span className="bad-t">−{f.deletions}</span>
                </small>
              </a>
            ))}
            </div>
          </nav>
          </aside>
        </div>
      )}
    </>
  );
}
