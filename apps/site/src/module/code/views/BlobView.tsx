// One file: where it sits in the tree, its code (or preview, or blame), and beside it the runs
// and commits that changed it.
import Link from "next/link";
import { Suspense } from "react";
import { Ico } from "@/module/app/components/Ico";
import { Icon } from "@/module/app/components/Icon";
import { St, runKind } from "@/module/app/components/State";
import { ago as shortAgo } from "@/module/app/format";
import { statusWord, type Run } from "@/module/actions/format";
import { blobPath, commitPath, runPath } from "@/lib/paths";
import type { Blame, Blob, Commit, Repo } from "../data.server";
import { ago, bytes, isImage, plural, stamp } from "../format";
import { CodePage } from "../components/CodePage";
import { Av, Crumb, historyHref, type RefMenu } from "../components/bits";
import { FileTree, FileTreeFrame } from "../components/FileTree";
import { LineAnchors } from "../components/LineAnchors";

export type BlobMode = "code" | "blame" | "preview";

export type BlobViewProps = {
  repo: Repo;
  gitRef: string;
  path: string;
  blob: Blob;
  /** The last few commits that changed the file, newest first. */
  history: Commit[];
  /** The latest run of each recent commit. */
  runs: Map<string, Run>;
  menu: RefMenu;
  mode: BlobMode;
  /** One highlighted HTML string per line, when the file has text to show. */
  lines: string[] | null;
  /** Rendered markdown, for a markdown file's preview. */
  previewHtml?: string;
  /** Blame when asked for, or why the API would not give it. */
  blame?: Blame | { status: number; message: string } | null;
  /** Same-origin raw bytes at the resolved commit. */
  rawHref: string;
  /** The API's language name for the file. */
  language?: string | null;
};

/** Copy puts the file in an attribute; past this it is left to Raw instead. */
const MAX_COPY = 256 * 1024;

function modeHref(base: string, mode: BlobMode, isMarkdown: boolean): string {
  const def: BlobMode = isMarkdown ? "preview" : "code";
  return mode === def ? base : `${base}?view=${mode}`;
}

export function BlobView({ repo, gitRef, path, blob, history, runs, menu, mode, lines, previewHtml, blame, rawHref, language }: BlobViewProps) {
  const o = repo.owner.username;
  const base = blobPath(o, repo.name, gitRef, path);
  const isMarkdown = previewHtml !== undefined;
  const text = blob.text ?? "";
  const lineCount = blob.lines ?? lines?.length ?? 0;

  let body: React.ReactNode;
  if (blob.binary) {
    body = isImage(path) ? (
      <div className="code-img">
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img src={rawHref} alt={path.split("/").pop()} />
      </div>
    ) : (
      <div className="code-empty">
        <b>Binary file not shown</b>
        {bytes(blob.size)}. Download it to open it.
        <div>
          <a className="btn ghost sm" href={rawHref} download={path.split("/").pop()}>
            <Icon id="d-download" />
            Download
          </a>
        </div>
      </div>
    );
  } else if (blob.truncated || lines === null) {
    body = (
      <div className="code-empty">
        <b>This file is too large to show here</b>
        It is {bytes(blob.size)}. Lorx shows files of up to 1 MB inline; the raw file has all of it.
        <div>
          <a className="btn ghost sm" href={rawHref}>
            View raw
          </a>
        </div>
      </div>
    );
  } else if (mode === "preview" && previewHtml !== undefined) {
    body = <div className="rd md prose" dangerouslySetInnerHTML={{ __html: previewHtml }} />;
  } else if (mode === "blame" && blame && "ranges" in blame) {
    body = <BlameTable repo={repo} blame={blame} lines={lines} />;
  } else if (mode === "blame" && blame && "status" in blame) {
    body = (
      <div className="code-empty">
        <b>Blame isn&apos;t available for this file</b>
        {blame.message}
      </div>
    );
  } else if (!text.length) {
    body = <div className="code-empty">This file is empty.</div>;
  } else {
    body = (
      <div className="code-t" data-lines="">
        <table>
          <tbody>
            {lines.map((l, i) => (
              <tr id={`L${i + 1}`} key={i}>
                <td className="ln">
                  <a href={`#L${i + 1}`} data-ln={i + 1}>
                    {i + 1}
                  </a>
                </td>
                <td dangerouslySetInnerHTML={{ __html: l || " " }} />
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  }

  const shown = !blob.binary && !blob.truncated && lines !== null;
  const last = history[0];
  const touching = history.flatMap((c) => runs.get(c.sha) ?? []);
  const views: [BlobMode, string][] = [...(isMarkdown ? [["preview", "Preview"] as [BlobMode, string]] : []), ["code", "Code"], ["blame", "Blame"]];
  return (
    <CodePage repo={repo}>
      <div className="blob">
        <FileTreeFrame menu={menu}>
          <Suspense fallback={null}>
            <FileTree owner={o} repo={repo.name} gitRef={gitRef} sha={blob.commit.sha} path={path} />
          </Suspense>
        </FileTreeFrame>
        <div className="stack" style={{ minWidth: 0 }}>
          <Crumb owner={o} repo={repo.name} gitRef={gitRef} path={path} />
          <section className="panel" data-od-id="file-view">
            <div className="panel-h file-h">
              {last ? (
                <>
                  <Av name={last.author.name} />
                  <Link className="ell" href={commitPath(o, repo.name, last.sha)} title={`${last.summary}\n${last.author.name}`}>
                    {last.summary}
                  </Link>
                  <span className="mono tip">
                    {last.short_sha} ·{" "}
                    <time dateTime={last.author.at} title={stamp(last.author.at)}>
                      {shortAgo(last.author.at)}
                    </time>
                  </span>
                </>
              ) : null}
              <div className="r">
                <span className="mono tip">
                  {shown ? plural(lineCount, "line") : bytes(blob.size)}
                  {language ? ` · ${language}` : ""}
                </span>
                <span className="seg" role="group" aria-label="View">
                  {shown
                    ? views.map(([m, label]) => (
                        <Link key={m} className={mode === m ? "on" : undefined} aria-current={mode === m ? "page" : undefined} href={modeHref(base, m, isMarkdown)}>
                          {label}
                        </Link>
                      ))
                    : null}
                  <a href={rawHref}>Raw</a>
                </span>
                {shown && text.length && text.length <= MAX_COPY ? (
                  <button type="button" className="iconbtn" data-copy={text} data-copy-msg="File copied." aria-label="Copy the file" title="Copy the file">
                    <Ico n="copy" />
                  </button>
                ) : null}
                <a className="iconbtn" href={rawHref} download={path.split("/").pop()} aria-label="Download the file" title={`Download (${bytes(blob.size)})`}>
                  <Ico n="download" />
                </a>
              </div>
            </div>
            {body}
          </section>
        </div>
        <aside className="stack" aria-label="About this file">
          {touching.length ? (
            <div className="panel">
              <div className="panel-h">
                <h2>Runs touching this file</h2>
              </div>
              {touching.map((r) => (
                <Link className="mainrow" key={r.number} href={runPath(o, repo.name, r.number)}>
                  <St kind={runKind(r)} />
                  <span className="ell">
                    {r.workflow} #{r.number}
                  </span>
                  <span className="m">{r.steps && r.status === "passed" ? `${r.steps_cached}/${r.steps} cached` : statusWord(r.status).toLowerCase()}</span>
                </Link>
              ))}
            </div>
          ) : null}
          {history.length ? (
            <div className="panel">
              <div className="panel-h">
                <h2>History</h2>
                <div className="r">
                  <Link className="lnk" href={historyHref(o, repo.name, gitRef, path)}>
                    All
                  </Link>
                </div>
              </div>
              {history.slice(0, 5).map((c) => (
                <Link className="mainrow" key={c.sha} href={commitPath(o, repo.name, c.sha)} title={`${c.summary}\n${c.author.name}`}>
                  <Ico n="commit" />
                  <span className="ell">{c.summary}</span>
                  <span className="m">
                    <time dateTime={c.author.at} title={stamp(c.author.at)}>
                      {shortAgo(c.author.at)}
                    </time>
                  </span>
                </Link>
              ))}
            </div>
          ) : null}
        </aside>
      </div>
      {mode === "code" || mode === "blame" ? <LineAnchors /> : null}
    </CodePage>
  );
}

function BlameTable({ repo, blame, lines }: { repo: Repo; blame: Blame; lines: string[] }) {
  const o = repo.owner.username;
  const commits = new Map(blame.commits.map((c) => [c.sha, c]));
  // Line number -> the range starting there.
  const starts = new Map(blame.ranges.map((r) => [r.start, r]));
  // Lines no range covers still get an (empty) blame cell, so the columns stay aligned.
  const covered = new Set<number>();
  for (const r of blame.ranges) for (let n = r.start; n <= r.end; n++) covered.add(n);
  return (
    <div className="code-t blame" data-lines="">
      <table>
        <tbody>
          {lines.map((l, i) => {
            const n = i + 1;
            const r = starts.get(n);
            const c: Commit | undefined = r ? commits.get(r.commit) : undefined;
            return (
              <tr id={`L${n}`} key={i} className={r ? "bstart" : undefined}>
                {r ? (
                  <td className="bl" rowSpan={r.end - r.start + 1}>
                    {c ? (
                      <div className="bl-in">
                        <time dateTime={c.author.at} title={stamp(c.author.at)}>
                          {ago(c.author.at).replace(/ ago$/, "")}
                        </time>
                        <Link href={commitPath(o, repo.name, c.sha)} title={c.summary}>
                          {c.summary}
                        </Link>
                        <small>
                          {c.author.name} · <code>{c.short_sha}</code>
                        </small>
                      </div>
                    ) : (
                      <div className="bl-in">
                        <time></time>
                        <code>{r.commit.slice(0, 7)}</code>
                      </div>
                    )}
                  </td>
                ) : covered.has(n) ? null : (
                  <td className="bl" />
                )}
                <td className="ln">
                  <a href={`#L${n}`} data-ln={n}>
                    {n}
                  </a>
                </td>
                <td dangerouslySetInnerHTML={{ __html: l || " " }} />
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
