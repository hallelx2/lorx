import Link from "next/link";
import { Icon } from "@/module/app/components/Icon";
import { blobPath, commitPath } from "@/lib/paths";
import type { Blame, Blob, Commit, Repo } from "../data.server";
import { ago, bytes, isImage, plural, stamp } from "../format";
import { CodePage } from "../components/CodePage";
import { Crumb, LastCommitBar, Toolbar, historyHref, type RefMenu } from "../components/bits";
import { LineAnchors } from "../components/LineAnchors";

export type BlobMode = "code" | "blame" | "preview";

export type BlobViewProps = {
  repo: Repo;
  gitRef: string;
  path: string;
  blob: Blob;
  lastCommit: Commit | null;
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

export function BlobView({ repo, gitRef, path, blob, lastCommit, menu, mode, lines, previewHtml, blame, rawHref, language }: BlobViewProps) {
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
          <a className="btn btn-ghost btn-s" href={rawHref} download={path.split("/").pop()}>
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
          <a className="btn btn-ghost btn-s" href={rawHref}>
            View raw
          </a>
        </div>
      </div>
    );
  } else if (mode === "preview" && previewHtml !== undefined) {
    body = <div className="readme-b prose" dangerouslySetInnerHTML={{ __html: previewHtml }} />;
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
      <div className="code" data-lines="">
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

  return (
    <CodePage repo={repo}>
      <Toolbar menu={menu}>
        <Crumb owner={o} repo={repo.name} gitRef={gitRef} path={path} leafIsFile />
      </Toolbar>
      <section className="box" data-od-id="file-view" style={{ overflow: "hidden" }}>
        {lastCommit ? (
          <LastCommitBar owner={o} repo={repo.name} commit={lastCommit} historyHref={historyHref(o, repo.name, gitRef, path)} historyLabel="History" />
        ) : null}
        <div className="file-h">
          {!blob.binary && !blob.truncated && lines ? (
            <div className="seg2" role="tablist" aria-label="View">
              {isMarkdown ? (
                <Link role="tab" aria-selected={mode === "preview"} href={modeHref(base, "preview", isMarkdown)}>
                  Preview
                </Link>
              ) : null}
              <Link role="tab" aria-selected={mode === "code"} href={modeHref(base, "code", isMarkdown)}>
                Code
              </Link>
              <Link role="tab" aria-selected={mode === "blame"} href={modeHref(base, "blame", isMarkdown)}>
                Blame
              </Link>
            </div>
          ) : null}
          <span className="fh-l">
            {!blob.binary && !blob.truncated ? (
              <b>{plural(lineCount, "line")}</b>
            ) : null}
            <span>{bytes(blob.size)}</span>
            {language ? <span className="lb">{language}</span> : null}
          </span>
          <div className="r">
            {!blob.binary && !blob.truncated && text.length <= MAX_COPY && text.length ? (
              <button className="btn btn-ghost btn-xs" data-copy={text} data-copy-msg="File copied.">
                <Icon id="d-copy" />
                Copy
              </button>
            ) : null}
            <a className="btn btn-ghost btn-xs" href={rawHref}>
              Raw
            </a>
            <a className="btn btn-ghost btn-xs" href={rawHref} download={path.split("/").pop()}>
              <Icon id="d-download" />
              Download
            </a>
          </div>
        </div>
        {body}
      </section>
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
    <div className="code blame" data-lines="">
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
