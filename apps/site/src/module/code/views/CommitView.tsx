import Link from "next/link";
import { Icon } from "@/module/app/components/Icon";
import { blobPath, commitPath, treePath } from "@/lib/paths";
import type { CommitDetail, Repo } from "../data.server";
import { ago, plural, stamp } from "../format";
import { CodePage } from "../components/CodePage";
import { ExternalChecks } from "../components/ExternalChecks";
import { Av, SigBadge } from "../components/bits";
import { DiffFileBlock, FileToc, diffId } from "../components/Diff";

export function CommitView({ repo, detail }: { repo: Repo; detail: CommitDetail }) {
  const o = repo.owner.username;
  const c = detail.commit;
  const self = commitPath(o, repo.name, c.sha);
  const sameCommitter = c.committer.name === c.author.name && c.committer.email === c.author.email;
  return (
    <CodePage repo={repo}>
      <section className="panel" data-od-id="commit-head">
        <div className="chead">
          <h2>{c.summary}</h2>
          {c.body ? <pre>{c.body}</pre> : null}
          <div className="who">
            <Av name={c.author.name} />
            <b title={c.author.email}>{c.author.name}</b>
            <span>
              authored{" "}
              <time dateTime={c.author.at} title={stamp(c.author.at)}>
                {ago(c.author.at)}
              </time>
            </span>
            {!sameCommitter ? (
              <span>
                · <b title={c.committer.email}>{c.committer.name}</b> committed{" "}
                <time dateTime={c.committer.at} title={stamp(c.committer.at)}>
                  {ago(c.committer.at)}
                </time>
              </span>
            ) : null}
            <SigBadge commit={c} />
          </div>
        </div>
        <div className="cmeta">
          <span>
            {c.parents.length === 0 ? "Root commit" : c.parents.length === 1 ? "Parent " : `${c.parents.length} parents `}
            {c.parents.map((p, i) => (
              <span key={p}>
                {i ? " + " : ""}
                <Link href={commitPath(o, repo.name, p)}>
                  <code>{p.slice(0, 7)}</code>
                </Link>
              </span>
            ))}
          </span>
          <span>
            Commit <code>{c.sha}</code>{" "}
            <button className="iconbtn" data-copy={c.sha} data-copy-msg="Commit sha copied." aria-label="Copy the full sha" style={{ display: "inline-grid", verticalAlign: "middle" }}>
              <Icon id="d-copy" />
            </button>
          </span>
          <span className="r">
            <Link href={treePath(o, repo.name, c.sha)}>
              <Icon id="i-code" /> Browse files
            </Link>
          </span>
        </div>
      </section>

      <ExternalChecks checks={detail.checks} />

      <div className="dstat">
        <span>
          <b>{plural(detail.files.length, "file")}</b> changed{detail.files_truncated ? " (more than are listed)" : ""}
        </span>
        <span className="add">+{detail.additions.toLocaleString("en-US")}</span>
        <span className="bad-t">−{detail.deletions.toLocaleString("en-US")}</span>
        {c.parents.length > 1 ? <span className="muted">Shown against the first parent, as git show does.</span> : null}
      </div>
      {detail.files.length > 1 ? <FileToc files={detail.files} /> : null}
      {detail.files.map((f) => (
        <DiffFileBlock
          key={f.path}
          file={f}
          viewHref={f.status !== "deleted" ? blobPath(o, repo.name, c.sha, f.path) : undefined}
          loadHref={`${self}?file=${encodeURIComponent(f.path)}#${diffId(f.path)}`}
        />
      ))}
      {!detail.files.length ? (
        <div className="panel code-empty">
          <b>No changes</b>This commit changes no files.
        </div>
      ) : null}
    </CodePage>
  );
}
