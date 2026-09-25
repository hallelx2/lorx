"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { api, LorxApiError, unwrap } from "@/lib/api";
import { comparePath, crPath } from "@/lib/paths";
import { Icon } from "@/module/app/components/Icon";

type Opt = { branches: string[]; tags: string[] };

/**
 * The design's ref picker (compare.html .refs): "into" and "from" selects of the repository's
 * branches and tags, and swap. Choosing one navigates to that comparison.
 */
export function ComparePicker({ owner, repo, base, head, refs }: { owner: string; repo: string; base: string; head: string; refs: Opt }) {
  const router = useRouter();
  const go = (b: string, h: string) => router.push(comparePath(owner, repo, b, h));
  const options = (current: string) => {
    const known = refs.branches.includes(current) || refs.tags.includes(current);
    return (
      <>
        {!known && current ? <option value={current}>{current}</option> : null}
        <optgroup label="Branches">
          {refs.branches.map((b) => (
            <option key={b} value={b}>
              {b}
            </option>
          ))}
        </optgroup>
        {refs.tags.length ? (
          <optgroup label="Tags">
            {refs.tags.map((t) => (
              <option key={t} value={t}>
                {t}
              </option>
            ))}
          </optgroup>
        ) : null}
      </>
    );
  };
  return (
    <>
      <Icon id="i-branch" />
      <label className="ref">
        <span>into</span>
        <select className="sel" aria-label="Base branch" value={base} onChange={(e) => go(e.target.value, head)}>
          {options(base)}
        </select>
      </label>
      <button className="icon-btn sm swap" aria-label="Swap branches" type="button" onClick={() => go(head, base)} disabled={!head}>
        <Icon id="d-swap" />
      </button>
      <label className="ref">
        <span>from</span>
        <select className="sel" aria-label="Branch to merge" value={head} onChange={(e) => go(base, e.target.value)}>
          {!head ? <option value="">Pick a branch</option> : null}
          {options(head)}
        </select>
      </label>
    </>
  );
}

const escHtml = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
/** The design's description preview (compare.html's md): paragraphs, "- " lists and `code`. */
const previewMd = (s: string) =>
  escHtml(s)
    .split(/\n\n+/)
    .map((p) => (/^- /m.test(p) ? `<ul>${p.split("\n").map((l) => `<li>${l.replace(/^- /, "")}</li>`).join("")}</ul>` : `<p>${p.replace(/\n/g, "<br>")}</p>`))
    .join("")
    .replace(/`([^`]+)`/g, "<code>$1</code>");

/**
 * The design's "Open a change request" form, wired to POST /repos/{o}/{r}/crs. On success it
 * goes to the new change request; a request already open for these branches is linked instead.
 */
export function OpenCrForm({ owner, repo, base, head, defaultTitle, defaultBody }: { owner: string; repo: string; base: string; head: string; defaultTitle: string; defaultBody: string }) {
  const router = useRouter();
  const [title, setTitle] = useState(defaultTitle);
  const [body, setBody] = useState(defaultBody);
  const [tab, setTab] = useState<"write" | "preview">("write");
  const [busy, setBusy] = useState(false);
  const [titleErr, setTitleErr] = useState(false);
  const [err, setErr] = useState("");

  const submit = async (draft: boolean) => {
    if (!title.trim()) {
      setTitleErr(true);
      document.getElementById("cr-title")?.focus();
      return;
    }
    setTitleErr(false);
    setErr("");
    setBusy(true);
    try {
      // The body is NewCrRequest and the answer CrDetail. The generated types map this path to
      // POST /repos's (the OpenAPI document reuses the operationId "create"), hence the casts.
      const cr = unwrap(
        await api().POST("/api/v1/repos/{owner}/{repo}/crs", {
          params: { path: { owner, repo } },
          body: { base, head, title: title.trim(), body, draft },
        } as never),
      ) as unknown as { number: number };
      window.LorxApp?.toast(`Opened #${cr.number}${draft ? " as a draft" : ""}.`);
      router.push(crPath(owner, repo, cr.number));
    } catch (e) {
      setBusy(false);
      if (e instanceof LorxApiError && e.code === "change_request_exists") {
        // The message names the open request ("#12"); go to it.
        const n = e.message.match(/#(\d+)/)?.[1];
        setErr(e.message);
        if (n) router.push(crPath(owner, repo, n));
        return;
      }
      setErr(e instanceof LorxApiError ? e.message : "Couldn't reach Lorx. Try again.");
    }
  };

  return (
    <form
      className="box formbox"
      noValidate
      data-od-id="cr-form"
      onSubmit={(e) => {
        e.preventDefault();
        void submit(false);
      }}
    >
      <div className="field">
        <label htmlFor="cr-title">Title</label>
        <input id="cr-title" className="inp title" value={title} onChange={(e) => setTitle(e.target.value)} aria-invalid={titleErr} />
        {titleErr ? <span className="err-t">Give the change a title.</span> : null}
      </div>
      <div className="field">
        <div className="ta-tabs" role="tablist">
          <button type="button" role="tab" aria-selected={tab === "write"} onClick={() => setTab("write")}>
            Write
          </button>
          <button type="button" role="tab" aria-selected={tab === "preview"} onClick={() => setTab("preview")}>
            Preview
          </button>
        </div>
        {tab === "write" ? (
          <textarea className="ta" aria-label="Description" value={body} onChange={(e) => setBody(e.target.value)} />
        ) : (
          <div className="preview prose" dangerouslySetInnerHTML={{ __html: previewMd(body) || '<p class="muted">Nothing to preview.</p>' }} />
        )}
        <span className="hint">Markdown.</span>
      </div>
      {err ? (
        <p className="err-t" role="alert">
          {err}
        </p>
      ) : null}
      <div className="open-row">
        <span className="muted" style={{ fontSize: "13.5px" }}>
          Merging <code>{head}</code> into <code>{base}</code>
        </span>
        <div className="r">
          <button type="button" className="btn btn-ghost btn-s" disabled={busy} onClick={() => void submit(true)}>
            Open as draft
          </button>
          <button className="btn btn-dark btn-s" disabled={busy}>
            {busy ? "Opening…" : "Open change request"}
          </button>
        </div>
      </div>
    </form>
  );
}
