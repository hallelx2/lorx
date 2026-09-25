import Link from "next/link";
import { Icon } from "@/module/app/components/Icon";
import { commitPath, commitsPath, treePath } from "@/lib/paths";
import type { Commit, Repo } from "../data.server";
import { ago, day, stamp } from "../format";
import { CodePage } from "../components/CodePage";
import { Crumb, SigBadge, Toolbar, type RefMenu } from "../components/bits";

export type CommitsViewProps = {
  repo: Repo;
  gitRef: string;
  /** Only commits that changed this path, when set. */
  path: string;
  commits: Commit[];
  menu: RefMenu;
  /** The next (older) page, when there is one. */
  olderHref: string | null;
  /** True when this is not the first page. */
  paged: boolean;
};

/** A ref's history, newest first, grouped by day as git log reads it. */
export function CommitsView({ repo, gitRef, path, commits, menu, olderHref, paged }: CommitsViewProps) {
  const o = repo.owner.username;
  const groups: [string, Commit[]][] = [];
  for (const c of commits) {
    const d = day(c.committer.at);
    const last = groups[groups.length - 1];
    if (last && last[0] === d) last[1].push(c);
    else groups.push([d, [c]]);
  }
  const first = commitsPath(o, repo.name, gitRef) + (path ? `?path=${encodeURIComponent(path)}` : "");
  return (
    <CodePage repo={repo}>
      <div className="ph">
        <div>
          <h1>History</h1>
          <p>
            Commits on <code>{menu.current}</code>
            {path ? (
              <>
                {" "}
                that changed <code>{path}</code>
              </>
            ) : null}
            , newest first.
          </p>
        </div>
      </div>
      <Toolbar menu={menu}>{path ? <Crumb owner={o} repo={repo.name} gitRef={gitRef} path={path} /> : null}</Toolbar>
      {!commits.length ? (
        <section className="box">
          <div className="code-empty">
            <b>No commits here</b>
            {path ? "Nothing on this ref has changed that path." : "This ref has no history."}
          </div>
        </section>
      ) : null}
      {groups.map(([d, cs]) => (
        <div key={d + cs[0].sha}>
          <h2 className="ch-day">
            <Icon id="i-commit" />
            Commits on {d}
          </h2>
          <section className="box rows">
            {cs.map((c) => (
              <div className="crow2" key={c.sha}>
                <div className="t">
                  <Link href={commitPath(o, repo.name, c.sha)} title={c.body ? `${c.summary}\n\n${c.body}` : c.summary}>
                    {c.summary}
                  </Link>
                  <small>
                    <b style={{ color: "var(--fg)", fontWeight: 600 }} title={c.author.email}>
                      {c.author.name}
                    </b>
                    {c.committer.name !== c.author.name ? <span>and {c.committer.name}</span> : null}
                    <span>
                      committed{" "}
                      <time dateTime={c.committer.at} title={stamp(c.committer.at)}>
                        {ago(c.committer.at)}
                      </time>
                    </span>
                    {c.parents.length > 1 ? <span className="lb">Merge</span> : null}
                    <SigBadge commit={c} />
                  </small>
                </div>
                <div className="r">
                  <button className="icon-btn sm" data-copy={c.sha} data-copy-msg="Commit sha copied." aria-label="Copy the full sha">
                    <Icon id="d-copy" />
                  </button>
                  <Link className="sha-btn" href={commitPath(o, repo.name, c.sha)}>
                    {c.short_sha}
                  </Link>
                  <Link className="icon-btn sm" href={treePath(o, repo.name, c.sha)} aria-label="Browse the files at this commit" title="Browse the files at this commit">
                    <Icon id="i-code" />
                  </Link>
                </div>
              </div>
            ))}
          </section>
        </div>
      ))}
      {paged || olderHref ? (
        <nav className="pager" aria-label="Pages">
          {paged ? (
            <Link className="btn btn-ghost btn-s" href={first}>
              Newest
            </Link>
          ) : null}
          {olderHref ? (
            <Link className="btn btn-ghost btn-s" href={olderHref}>
              Older
              <Icon id="d-chev-r" />
            </Link>
          ) : null}
        </nav>
      ) : null}
    </CodePage>
  );
}
