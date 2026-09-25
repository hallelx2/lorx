// A diff in the design's markup (app.css .diff / .diff-h / .diff-b, as change-request.html draws
// it), from the API's DiffFile: hunks exactly as git shows them, highlighted per hunk.
import Link from "next/link";
import { Icon } from "@/module/app/components/Icon";
import type { DiffFile } from "../data.server";
import { highlightLines, languageFor } from "../highlight.server";

/** A stable anchor for a file's diff. */
export function diffId(path: string): string {
  return `diff-${path.replace(/[^A-Za-z0-9_.-]+/g, "-")}`;
}

const STATUS: Record<string, string> = { added: "Added", deleted: "Deleted", renamed: "Renamed", modified: "" };

type Props = {
  file: DiffFile;
  /** Where the file lives on the new side (a blob link), when it still exists. */
  viewHref?: string;
  /** Where to load the file's whole diff when the API left its hunks out. */
  loadHref: string;
};

export function DiffFileBlock({ file, viewHref, loadHref }: Props) {
  const language = languageFor(file.path);
  const status = STATUS[file.status] ?? file.status;
  let body: React.ReactNode;
  if (file.binary) body = <p className="diff-note-p">Binary file, not shown.</p>;
  else if (file.large) body = <p className="diff-note-p">This file is over 1 MB on one side, too large to diff here.</p>;
  else if (file.hunks_omitted)
    body = (
      <p className="diff-note-p">
        This diff is long, so it was left out to keep the page fast.{" "}
        <Link href={loadHref} scroll={false}>
          Load the diff
        </Link>
      </p>
    );
  else if (!file.hunks.length)
    body = <p className="diff-note-p">{file.status === "renamed" ? "Renamed without changes." : "No changes to the content (only the mode changed, or the file is empty)."}</p>;
  else
    body = (
      <div className="diff-b">
        <table>
          <tbody>
            {file.hunks.map((h, hi) => {
              const html = highlightLines(h.lines.map((l) => l.text).join("\n"), language);
              return [
                <tr className="hunk" key={`h${hi}`}>
                  <td className="n"></td>
                  <td className="n"></td>
                  <td className="m"></td>
                  <td className="t">{h.header}</td>
                </tr>,
                ...h.lines.map((l, li) => (
                  <tr className={l.kind} key={`${hi}-${li}`}>
                    <td className="n">{l.old ?? ""}</td>
                    <td className="n">{l.new ?? ""}</td>
                    <td className="m">{l.kind === "add" ? "+" : l.kind === "del" ? "−" : " "}</td>
                    <td className="t">
                      <span dangerouslySetInnerHTML={{ __html: html[li] || " " }} />
                      {l.no_newline ? <span className="nonl" title="No newline at end of file"> ⏎̸</span> : null}
                    </td>
                  </tr>
                )),
              ];
            })}
          </tbody>
        </table>
      </div>
    );

  return (
    <div className="diff" id={diffId(file.path)}>
      <div className="diff-h">
        <button className="fold" data-fold="" aria-expanded="true" aria-label="Fold this file">
          <Icon id="d-chev-d" />
        </button>
        <span className="fn">
          {file.old_path && file.old_path !== file.path ? (
            <>
              <span className="muted">{file.old_path} → </span>
            </>
          ) : null}
          {viewHref ? <Link href={viewHref}>{file.path}</Link> : file.path}
        </span>
        {status ? <span className="lb">{status}</span> : null}
        <span className="r">
          {!file.large ? (
            <span className="ch">
              <span className="add">+{file.additions}</span> <span className="bad-t">−{file.deletions}</span>
            </span>
          ) : null}
        </span>
      </div>
      {body}
    </div>
  );
}

/** The list of changed files above the diffs, each linking to its diff. */
export function FileToc({ files }: { files: DiffFile[] }) {
  return (
    <section className="box rows ftoc" aria-label="Files changed">
      {files.map((f) => (
        <a href={`#${diffId(f.path)}`} key={f.path}>
          <Icon id="d-file" />
          <span className="p">
            {f.path}
            {f.status !== "modified" ? <span className="st">{STATUS[f.status] ?? f.status}</span> : null}
          </span>
          <span className="ch">
            {f.large ? (
              <span className="muted">large</span>
            ) : (
              <>
                <span className="add">+{f.additions}</span> <span className="bad-t">−{f.deletions}</span>
              </>
            )}
          </span>
        </a>
      ))}
    </section>
  );
}
