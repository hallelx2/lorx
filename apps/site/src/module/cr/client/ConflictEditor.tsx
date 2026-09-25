"use client";
// Resolving conflicts in the browser (GET …/conflicts, POST …/resolve). Each conflicting file
// opens with git's merged text and its diff3 markers. Resolve each block by hand in the editor,
// or with one click: keep the change's side, the base branch's, both, or the original. A whole
// file can instead be taken from one side or deleted, which is also the only way for binary,
// submodule and oversized files. The resolution is sent with the head and base it was made
// against, so a push in between is refused (`moved`) rather than overwritten.
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useMemo, useState } from "react";
import { Icon } from "@/module/app/components/Icon";
import { crPath } from "@/lib/paths";
import type { ConflictFile, Conflicts, ResolvedFile } from "../types";
import { api, LorxApiError, messageOf, send } from "./mutate";

type Mode = { kind: "edit"; text: string } | { kind: "take"; side: "ours" | "theirs" | "base" } | { kind: "delete" };

type Block = { start: number; end: number; ours: string[]; base: string[] | null; theirs: string[] };

/** The conflict blocks still in `text`: <<<<<<< ours ||||||| base ======= theirs >>>>>>>, by line. */
function blocks(lines: string[]): Block[] {
  const out: Block[] = [];
  for (let i = 0; i < lines.length; i++) {
    if (!lines[i].startsWith("<<<<<<<")) continue;
    let j = i + 1;
    const ours: string[] = [];
    let base: string[] | null = null;
    const theirs: string[] = [];
    let part: "ours" | "base" | "theirs" = "ours";
    let closed = false;
    for (; j < lines.length; j++) {
      const l = lines[j];
      if (part === "ours" && l.startsWith("|||||||")) {
        part = "base";
        base = [];
        continue;
      }
      if ((part === "ours" || part === "base") && l === "=======") {
        part = "theirs";
        continue;
      }
      if (part === "theirs" && l.startsWith(">>>>>>>")) {
        closed = true;
        break;
      }
      if (l.startsWith("<<<<<<<")) break;
      (part === "ours" ? ours : part === "base" ? base! : theirs).push(l);
    }
    if (!closed) continue;
    out.push({ start: i, end: j, ours, base, theirs });
    i = j;
  }
  return out;
}

const hasMarkers = (text: string) => /^(<<<<<<<|>>>>>>>)( |$)/m.test(text);

function FileCard({ f, mode, setMode, headRef, baseRef, index }: { f: ConflictFile; mode: Mode; setMode: (m: Mode) => void; headRef: string; baseRef: string; index: number }) {
  const [showSides, setShowSides] = useState(false);
  const text = mode.kind === "edit" ? mode.text : "";
  const lines = useMemo(() => text.split("\n"), [text]);
  const open = useMemo(() => (mode.kind === "edit" ? blocks(lines) : []), [mode.kind, lines]);
  const editable = !f.binary && !f.too_large && !f.unresolvable_here && f.merged != null;
  const done = mode.kind !== "edit" || (editable && !hasMarkers(mode.text));

  const replace = (b: Block, with_: string[]) => {
    const next = [...lines.slice(0, b.start), ...with_, ...lines.slice(b.end + 1)];
    setMode({ kind: "edit", text: next.join("\n") });
  };

  return (
    <div className={`cf-file${done ? " done" : ""}`} id={`cf${index}`}>
      <div className="cf-head">
        <Icon id="d-file" />
        <span className="fn">{f.path}</span>
        <span className={`st ${done ? "ok" : "bad"}`}>
          {mode.kind === "take"
            ? `Taking ${mode.side === "ours" ? `${headRef}’s version` : mode.side === "theirs" ? `${baseRef}’s version` : "the original version"}`
            : mode.kind === "delete"
              ? "Deleting the file"
              : done
                ? "Resolved"
                : `${open.length || "Unfinished"} conflict${open.length === 1 ? "" : "s"} left`}
        </span>
        <div className="r">
          {editable ? (
            <button type="button" className="btn btn-ghost btn-xs" aria-pressed={mode.kind === "edit"} onClick={() => setMode({ kind: "edit", text: f.merged ?? "" })}>
              {mode.kind === "edit" ? "Start over" : "Edit by hand"}
            </button>
          ) : null}
          {f.ours != null || f.binary || f.too_large ? (
            <button type="button" className="btn btn-ghost btn-xs" aria-pressed={mode.kind === "take" && mode.side === "ours"} onClick={() => setMode({ kind: "take", side: "ours" })}>
              Take {headRef}’s
            </button>
          ) : null}
          {f.theirs != null || f.binary || f.too_large ? (
            <button type="button" className="btn btn-ghost btn-xs" aria-pressed={mode.kind === "take" && mode.side === "theirs"} onClick={() => setMode({ kind: "take", side: "theirs" })}>
              Take {baseRef}’s
            </button>
          ) : null}
          <button type="button" className="btn btn-ghost btn-xs" aria-pressed={mode.kind === "delete"} onClick={() => setMode({ kind: "delete" })}>
            <Icon id="d-trash" />
            Delete
          </button>
        </div>
      </div>
      {f.unresolvable_here ? (
        <div className="cf-editor">
          <p className="cr-err">
            <Icon id="d-fail" />
            <span>This file’s name isn’t valid UTF-8, so it can only be resolved locally with git.</span>
          </p>
        </div>
      ) : !editable ? (
        <div className="cf-editor">
          <p className="cr-note">
            {f.binary ? "A binary file (or a submodule): it can’t be merged line by line." : "Too large to edit in the browser."} Take one side’s version as it is, or delete it.
            {f.ours == null ? ` ${headRef} deleted it.` : ""}
            {f.theirs == null ? ` ${baseRef} deleted it.` : ""}
          </p>
        </div>
      ) : mode.kind === "edit" ? (
        <>
          {f.hunks.length ? (
            <div className="cf-hunk">
              <div className="cf-hunk-h">
                <span>
                  {f.ours == null ? `${headRef} deleted this file. ` : f.theirs == null ? `${baseRef} deleted this file. ` : f.base == null ? "Both sides added this file. " : ""}
                  {f.hunks.length} conflicting hunk{f.hunks.length === 1 ? "" : "s"} as git found them
                </span>
                <div className="r">
                  <button type="button" className="tog" onClick={() => setShowSides((v) => !v)} aria-expanded={showSides}>
                    {showSides ? "Hide the three sides" : "Show the three sides"}
                  </button>
                </div>
              </div>
              {showSides
                ? f.hunks.map((h, i) => (
                    <div className="cf-sides" key={i}>
                      <div className="cf-side ours">
                        <h4>
                          {headRef} (this change) · line {h.line}
                        </h4>
                        <pre>{h.ours.join("\n")}</pre>
                      </div>
                      <div className="cf-side">
                        <h4>Merge base (original)</h4>
                        <pre>{h.base.join("\n")}</pre>
                      </div>
                      <div className="cf-side theirs">
                        <h4>{baseRef}</h4>
                        <pre>{h.theirs.join("\n")}</pre>
                      </div>
                    </div>
                  ))
                : null}
            </div>
          ) : null}
          {open.map((b, i) => (
            <div className="cf-hunk" key={`${b.start}-${i}`}>
              <div className="cf-hunk-h">
                <span>
                  Conflict {i + 1} at line {b.start + 1}
                </span>
                <div className="r cf-seg">
                  <button type="button" className="btn btn-ghost btn-xs" onClick={() => replace(b, b.ours)}>
                    Keep {headRef}’s
                  </button>
                  <button type="button" className="btn btn-ghost btn-xs" onClick={() => replace(b, b.theirs)}>
                    Keep {baseRef}’s
                  </button>
                  <button type="button" className="btn btn-ghost btn-xs" onClick={() => replace(b, [...b.ours, ...b.theirs])}>
                    Keep both
                  </button>
                  {b.base ? (
                    <button type="button" className="btn btn-ghost btn-xs" onClick={() => replace(b, b.base!)}>
                      Keep the original
                    </button>
                  ) : null}
                </div>
              </div>
            </div>
          ))}
          <div className="cf-editor">
            <label className="sr-only" htmlFor={`cf-ta-${index}`}>
              Resolved text of {f.path}
            </label>
            <textarea
              id={`cf-ta-${index}`}
              spellCheck={false}
              value={mode.text}
              rows={Math.min(40, Math.max(10, lines.length + 1))}
              onChange={(e) => setMode({ kind: "edit", text: e.target.value })}
            />
            <span className="hint">
              Between <code>&lt;&lt;&lt;&lt;&lt;&lt;&lt;</code> and <code>=======</code> is {headRef}’s text (after <code>|||||||</code>, the original); after it, {baseRef}’s. Remove every marker line to finish the file.
            </span>
          </div>
        </>
      ) : null}
    </div>
  );
}

type Props = { owner: string; repo: string; n: number; title: string; headRef: string; baseRef: string; conflicts: Conflicts; canResolve: boolean };

export function ConflictEditor({ owner, repo, n, title, headRef, baseRef, conflicts, canResolve }: Props) {
  const router = useRouter();
  const crlf = (f: ConflictFile) => (f.merged ?? "").includes("\r\n");
  const [modes, setModes] = useState<Mode[]>(() =>
    conflicts.files.map((f) => (!f.binary && !f.too_large && f.merged != null ? { kind: "edit", text: f.merged.replace(/\r\n/g, "\n") } : f.ours != null ? { kind: "take", side: "ours" } : { kind: "delete" })),
  );
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<{ text: string; moved?: boolean } | null>(null);

  const done = conflicts.files.map((f, i) => {
    const m = modes[i];
    return !f.unresolvable_here && (m.kind !== "edit" || !hasMarkers(m.text));
  });
  const left = done.filter((d) => !d).length;
  const blocked = conflicts.truncated || conflicts.files.some((f) => f.unresolvable_here);

  const submit = async () => {
    setBusy(true);
    setErr(null);
    const files: ResolvedFile[] = conflicts.files.map((f, i) => {
      const m = modes[i];
      if (m.kind === "take") return { path: f.path, take: m.side };
      if (m.kind === "delete") return { path: f.path, delete: true };
      return { path: f.path, content: crlf(f) ? m.text.replace(/\n/g, "\r\n") : m.text };
    });
    try {
      const r = await send((headers) =>
        api().POST("/api/v1/repos/{owner}/{repo}/crs/{number}/resolve", {
          params: { path: { owner, repo, number: n } },
          headers,
          body: { head_sha: conflicts.head_sha, base_sha: conflicts.base_sha, files, message: message.trim() || null },
        }),
      );
      (window as unknown as { LorxApp?: { toast: (m: string) => void } }).LorxApp?.toast(`Resolved in ${r.commit.slice(0, 7)} on ${headRef}.`);
      router.push(crPath(owner, repo, n));
    } catch (e) {
      if (e instanceof LorxApiError && e.code === "moved") setErr({ text: `${headRef} or ${baseRef} moved since you started (someone pushed). Reload for the new conflicts; your edits here will be lost, so copy anything you need first.`, moved: true });
      else if (e instanceof LorxApiError && e.code === "refused") setErr({ text: `A branch rule on ${headRef} refused the resolution: ${e.message}` });
      else if (e instanceof LorxApiError && e.code === "change_request_closed") setErr({ text: "The change request was closed or merged meanwhile." });
      else setErr({ text: messageOf(e) });
      setBusy(false);
    }
  };

  return (
    <>
      <div className="ph">
        <div>
          <h1>Resolve conflicts</h1>
          <p>
            <Link href={crPath(owner, repo, n)} style={{ textDecoration: "underline", textUnderlineOffset: "3px" }}>
              {title} #{n}
            </Link>{" "}
            conflicts with <code>{baseRef}</code> in {conflicts.files.length} file{conflicts.files.length === 1 ? "" : "s"}. Resolving makes a merge commit of {baseRef} into {headRef}.
          </p>
        </div>
      </div>
      {conflicts.truncated ? <p className="cr-err" style={{ marginBottom: "14px" }}><Icon id="d-fail" /><span>More than 300 files conflict. Resolve these locally with git.</span></p> : null}
      <div className="cf-files">
        {conflicts.files.map((f, i) => (
          <FileCard key={f.path} f={f} index={i} mode={modes[i]} setMode={(m) => setModes((all) => all.map((x, k) => (k === i ? m : x)))} headRef={headRef} baseRef={baseRef} />
        ))}
      </div>
      <div className="cf-bar">
        <span className={left ? "bad-t" : undefined} style={{ fontSize: "13.5px", fontWeight: 600 }}>
          {left ? `${left} file${left === 1 ? "" : "s"} still conflicting` : "Every file is resolved"}
        </span>
        <input className="inp" value={message} onChange={(e) => setMessage(e.target.value)} placeholder="Commit message (optional; one naming the files by default)" aria-label="Commit message" />
        <div className="r">
          <Link className="btn btn-ghost btn-s" href={crPath(owner, repo, n)}>
            Cancel
          </Link>
          <button type="button" className="btn btn-dark btn-s" disabled={!canResolve || busy || left > 0 || blocked} onClick={() => void submit()}>
            {busy ? "Committing…" : "Commit the resolution"}
          </button>
        </div>
        {err ? (
          <div className="cr-err" role="alert" style={{ width: "100%" }}>
            <Icon id="d-fail" />
            <span>{err.text}</span>
            {err.moved ? (
              <span className="acts">
                <button type="button" className="btn btn-dark btn-xs" onClick={() => location.reload()}>
                  Reload
                </button>
              </span>
            ) : null}
          </div>
        ) : null}
        {!canResolve ? <span className="muted" style={{ fontSize: "12.5px", width: "100%" }}>Only people who can push to {headRef} can resolve its conflicts here.</span> : null}
      </div>
    </>
  );
}
