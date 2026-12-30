import Link from "next/link";
import compareCss from "@/module/app/styles/compare";
import { Icon } from "@/module/app/components/Icon";
import { blobPath, commitPath, comparePath, treePath } from "@/lib/paths";
import type { Comparison, Repo } from "../data.server";
import { ago, plural, stamp } from "../format";
import { CodePage } from "../components/CodePage";
import { DiffFileBlock, FileToc, diffId } from "../components/Diff";
import { ComparePicker, OpenCrForm } from "../components/CompareControls";

export type CompareViewProps = {
  repo: Repo;
  base: string;
  head: string;
  /** Null until a head is picked. */
  cmp: Comparison | null;
  refs: { branches: string[]; tags: string[] };
  /** Opening a change request needs both sides to be branches. */
  canOpen: boolean;
  /** `?file=` was asked for: open on the files tab. */
  filesFirst: boolean;
};

/** A title for the change: the one commit's summary, or the branch name made readable. */
function suggestTitle(head: string, cmp: Comparison): string {
  if (cmp.commits.length === 1) return cmp.commits[0].summary;
  const last = head.split("/").pop() ?? head;
  const t = last.replace(/[-_]+/g, " ").trim();
  return t ? t[0].toUpperCase() + t.slice(1) : head;
}

export function CompareView({ repo, base, head, cmp, refs, canOpen, filesFirst }: CompareViewProps) {
  const o = repo.owner.username;
  const adds = cmp ? cmp.files.reduce((s, f) => s + f.additions, 0) : 0;
  const dels = cmp ? cmp.files.reduce((s, f) => s + f.deletions, 0) : 0;
  const self = comparePath(o, repo.name, base, head);

  let status: React.ReactNode = null;
  if (!head) status = <span className="status" role="status">Pick a branch to compare with {base}.</span>;
  else if (base === head)
    status = (
      <span className="status bad" role="status">
        <Icon id="d-fail" />
        These are the same branch. Pick two different ones.
      </span>
    );
  else if (cmp && !cmp.merge_base)
    status = (
      <span className="status bad" role="status">
        <Icon id="d-fail" />
        {base} and {head} share no history.
      </span>
    );
  else if (cmp && cmp.ahead === 0)
    status = (
      <span className="status bad" role="status">
        <Icon id="d-fail" />
        Nothing to compare: {base} already has everything in {head}.
      </span>
    );
  else if (cmp)
    status = (
      <span className="status ok" role="status">
        <Icon id="d-okc" />
        {plural(cmp.ahead, "commit")} · {plural(cmp.files.length, "file")} · <span className="add mono">+{adds}</span> <span className="bad-t mono">−{dels}</span>
      </span>
    );

  const hasChanges = !!cmp && cmp.ahead > 0 && !!cmp.merge_base && base !== head;

  return (
    <CodePage repo={repo} tab="crs" extraCss={compareCss}>
      <div className="ph sub-ph">
        <div>
          <h2>{canOpen && hasChanges ? "Open a change request" : "Compare changes"}</h2>
          <p className="sub">Pick what to merge into what. The comparison is three-dot: what {head || "the branch"} adds since it left {base}.</p>
        </div>
      </div>
      <div className="refs" data-od-id="ref-picker">
        <ComparePicker owner={o} repo={repo.name} base={base} head={head} refs={refs} />
        {status}
      </div>

      {cmp && hasChanges ? (
        <div className="cmp-grid">
          <div style={{ minWidth: 0 }}>
            {canOpen ? (
              <OpenCrForm
                owner={o}
                repo={repo.name}
                base={base}
                head={head}
                defaultTitle={suggestTitle(head, cmp)}
                defaultBody={cmp.commits.length === 1 ? cmp.commits[0].body : cmp.commits.map((c) => `- ${c.summary}`).join("\n")}
              />
            ) : null}
            <div className="utabs" role="tablist" data-utabs="" style={{ marginTop: canOpen ? "26px" : 0 }}>
              <button role="tab" aria-selected={!filesFirst} aria-controls="p-commits" data-hash="commits">
                <Icon id="i-commit" />
                Commits <span className="n">{cmp.ahead}</span>
              </button>
              <button role="tab" aria-selected={filesFirst} aria-controls="p-files" data-hash="files">
                <Icon id="d-file" />
                Files changed <span className="n">{cmp.files.length}</span>
              </button>
            </div>
            <section id="p-commits" className="box rows" style={{ marginTop: "14px" }} hidden={filesFirst}>
              {cmp.commits.map((c) => (
                <div className="crow" key={c.sha}>
                  <Icon id="i-commit" />
                  <div>
                    <Link href={commitPath(o, repo.name, c.sha)} style={{ fontWeight: 500 }}>
                      {c.summary}
                    </Link>
                    <small>
                      {c.author.name} ·{" "}
                      <time dateTime={c.author.at} title={stamp(c.author.at)}>
                        {ago(c.author.at)}
                      </time>
                    </small>
                  </div>
                  <Link href={commitPath(o, repo.name, c.sha)}>
                    <code>{c.short_sha}</code>
                  </Link>
                </div>
              ))}
              {cmp.ahead > cmp.commits.length ? (
                <p className="diff-note-p">The first {cmp.commits.length} of {cmp.ahead} commits are listed.</p>
              ) : null}
            </section>
            <div id="p-files" style={{ marginTop: "14px" }} hidden={!filesFirst}>
              {cmp.files.length > 1 ? <FileToc files={cmp.files} /> : null}
              {cmp.files.map((f) => (
                <DiffFileBlock
                  key={f.path}
                  file={f}
                  viewHref={f.status !== "deleted" ? blobPath(o, repo.name, head, f.path) : undefined}
                  loadHref={`${self}?file=${encodeURIComponent(f.path)}#${diffId(f.path)}`}
                />
              ))}
              {cmp.files_truncated ? <p className="diff-note-p">More files changed than are listed here.</p> : null}
            </div>
          </div>
          <aside className="meta-side sticky" data-od-id="cr-meta">
            <section>
              <h3>Comparing</h3>
              <ul>
                <li>
                  <Icon id="i-branch" />
                  <Link href={treePath(o, repo.name, base)}>
                    <code>{base}</code>
                  </Link>
                  <span className="muted">base</span>
                </li>
                <li>
                  <Icon id="i-branch" />
                  <Link href={treePath(o, repo.name, head)}>
                    <code>{head}</code>
                  </Link>
                  <span className="muted">head</span>
                </li>
              </ul>
            </section>
            <section>
              <h3>Divergence</h3>
              <div style={{ display: "grid", gap: "6px", fontSize: "13.5px" }}>
                <div>
                  <b>{plural(cmp.ahead, "commit")}</b> ahead of {base}
                </div>
                <div>
                  <b>{plural(cmp.behind, "commit")}</b> behind {base}
                </div>
                {cmp.merge_base ? (
                  <div className="muted">
                    Merge base{" "}
                    <Link href={commitPath(o, repo.name, cmp.merge_base)}>
                      <code>{cmp.merge_base.slice(0, 7)}</code>
                    </Link>
                  </div>
                ) : null}
              </div>
            </section>
            {!canOpen ? (
              <section>
                <p className="muted" style={{ fontSize: "13px" }}>
                  A change request merges one branch into another; pick branches on both sides to open one.
                </p>
              </section>
            ) : null}
          </aside>
        </div>
      ) : null}
    </CodePage>
  );
}
