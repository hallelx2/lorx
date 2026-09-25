"use client";
// Opening a change request: pick the branches (the page re-renders the comparison on the
// server for each pair), write a title and description, open it or open it as a draft, then go
// to it. Errors from the server (a request already open for the pair, nothing new, no shared
// history) are shown where the person is looking.
import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { Icon } from "@/module/app/components/Icon";
import { crPath } from "@/lib/paths";
import { crNewPath } from "../format";
import { Markdown } from "../components/Markdown";
import { api, messageOf, send } from "./mutate";

type Branch = { name: string; default: boolean };

export function RefPicker({ owner, repo, branches, base, head, status }: { owner: string; repo: string; branches: Branch[]; base: string; head?: string; status: React.ReactNode }) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const go = (b: string, h?: string) => start(() => router.replace(crNewPath(owner, repo, b, h), { scroll: false }));
  return (
    <div className="refs" data-od-id="ref-picker" aria-busy={pending || undefined}>
      <Icon id="i-branch" />
      <label className="ref">
        <span>into</span>
        <select className="sel" aria-label="Base branch" value={base} onChange={(e) => go(e.target.value, head)}>
          {branches.map((b) => (
            <option key={b.name} value={b.name}>
              {b.name}
            </option>
          ))}
        </select>
      </label>
      <button
        type="button"
        className="icon-btn sm swap"
        aria-label="Swap branches"
        disabled={!head}
        onClick={() => head && go(head, base)}
      >
        <Icon id="d-swap" />
      </button>
      <label className="ref">
        <span>from</span>
        <select className="sel" aria-label="Branch to merge" value={head ?? ""} onChange={(e) => go(base, e.target.value)}>
          {head ? null : <option value="">Pick a branch</option>}
          {branches.map((b) => (
            <option key={b.name} value={b.name}>
              {b.name}
            </option>
          ))}
        </select>
      </label>
      {pending ? (
        <span className="status" role="status">
          <Icon id="d-run" />
          Comparing…
        </span>
      ) : (
        status
      )}
    </div>
  );
}

export function NewCrForm({ owner, repo, base, head, defaultTitle, defaultBody, disabled }: { owner: string; repo: string; base: string; head: string; defaultTitle: string; defaultBody: string; disabled: boolean }) {
  const router = useRouter();
  const [title, setTitle] = useState(defaultTitle);
  const [body, setBody] = useState(defaultBody);
  const [preview, setPreview] = useState(false);
  const [busy, setBusy] = useState<"open" | "draft" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [titleErr, setTitleErr] = useState(false);

  const open = async (draft: boolean) => {
    if (!title.trim()) {
      setTitleErr(true);
      return;
    }
    setBusy(draft ? "draft" : "open");
    setError(null);
    try {
      const cr = await send((headers) =>
        api().POST("/api/v1/repos/{owner}/{repo}/crs", {
          params: { path: { owner, repo } },
          headers,
          body: { base, head, title: title.trim(), body, draft },
        }),
      );
      router.push(crPath(owner, repo, cr.number));
    } catch (e) {
      setBusy(null);
      setError(messageOf(e));
    }
  };

  return (
    <form
      className="box formbox"
      noValidate
      data-od-id="cr-form"
      onSubmit={(e) => {
        e.preventDefault();
        void open(false);
      }}
      style={disabled ? { opacity: 0.4, pointerEvents: "none" } : undefined}
    >
      <div className="field">
        <label htmlFor="t">Title</label>
        <input
          id="t"
          className="inp title"
          value={title}
          aria-invalid={titleErr || undefined}
          onChange={(e) => {
            setTitle(e.target.value);
            setTitleErr(false);
          }}
        />
        {titleErr ? <span className="err-t">Give the change a title.</span> : null}
      </div>
      <div className="field">
        <div className="ta-tabs" role="tablist">
          <button type="button" role="tab" aria-selected={!preview} onClick={() => setPreview(false)}>
            Write
          </button>
          <button type="button" role="tab" aria-selected={preview} onClick={() => setPreview(true)}>
            Preview
          </button>
        </div>
        {preview ? (
          <div className="preview prose cmt-b">
            <Markdown text={body} empty="Nothing to preview." />
          </div>
        ) : (
          <textarea className="ta" aria-label="Description" value={body} onChange={(e) => setBody(e.target.value)} placeholder="What changes, and why. Markdown works." />
        )}
        <span className="hint">Markdown: headings, lists, tables, task lists and code blocks.</span>
      </div>
      {error ? (
        <div className="cr-err" role="alert">
          <Icon id="d-fail" />
          <span>{error}</span>
        </div>
      ) : null}
      <div className="open-row">
        <div className="r">
          <button type="button" className="btn btn-ghost btn-s" disabled={!!busy} onClick={() => void open(true)}>
            {busy === "draft" ? "Opening…" : "Open as draft"}
          </button>
          <button className="btn btn-dark btn-s" disabled={!!busy}>
            {busy === "open" ? "Opening…" : "Open change request"}
          </button>
        </div>
      </div>
    </form>
  );
}
