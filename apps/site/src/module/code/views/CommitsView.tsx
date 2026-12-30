import Link from "next/link";
import { Ico } from "@/module/app/components/Ico";
import { St, Strip, runKind } from "@/module/app/components/State";
import { agoPhrase } from "@/module/app/format";
import type { Run } from "@/module/actions/format";
import { branchesPath, commitPath, commitsPath, runPath, treePath } from "@/lib/paths";
import type { Commit, Repo } from "../data.server";
import { dayLabel, plural, stamp } from "../format";
import { CodePage } from "../components/CodePage";
import { Av, Crumb, Refs, SigBadge, type RefMenu } from "../components/bits";

export type CommitsViewProps = {
  repo: Repo;
  gitRef: string;
  /** Only commits that changed this path, when set. */
  path: string;
  commits: Commit[];
  /** The latest run of each recent commit. */
  runs: Map<string, Run>;
  branchCount: number;
  menu: RefMenu;
  /** The next (older) page, when there is one. */
  olderHref: string | null;
  /** True when this is not the first page. */
  paged: boolean;
};

/** A ref's history, newest first, grouped by day as git log reads it. */
export function CommitsView({ repo, gitRef, path, commits, runs, branchCount, menu, olderHref, paged }: CommitsViewProps) {
  const o = repo.owner.username;
  const n = repo.name;
  const groups: [string, Commit[]][] = [];
  for (const c of commits) {
    const d = dayLabel(c.committer.at);
    const last = groups[groups.length - 1];
    if (last && last[0] === d) last[1].push(c);
    else groups.push([d, [c]]);
  }
  const first = commitsPath(o, n, gitRef) + (path ? `?path=${encodeURIComponent(path)}` : "");
  return (
    <CodePage repo={repo}>
      <div className="ph sub-ph">
        <div>
          <h2>Commits</h2>
          {path ? <Crumb owner={o} repo={n} gitRef={gitRef} path={path} /> : null}
        </div>
        <div className="acts">
          <Refs menu={menu} />
          <Link className="btn ghost sm" href={branchesPath(o, n)}>
            {plural(branchCount, "branch", "branches")}
          </Link>
        </div>
      </div>
      {!commits.length ? (
        <div className="panel code-empty">
          <b>No commits here</b>
          {path ? "Nothing on this ref has changed that path." : "This ref has no history."}
        </div>
      ) : (
        <div className="ctl">
          {groups.map(([d, cs]) => (
            <div key={d + cs[0].sha} style={{ display: "contents" }}>
              <h3 className="cday">
                <Ico n="commit" />
                {d}
              </h3>
              <div className="panel">
                {cs.map((c) => {
                  const run = runs.get(c.sha);
                  return (
                    <div className="crow" key={c.sha}>
                      <Av name={c.author.name} />
                      <div>
                        <p className="t">
                          <Link href={commitPath(o, n, c.sha)} title={c.body ? `${c.summary}\n\n${c.body}` : c.summary}>
                            {c.summary}
                          </Link>
                        </p>
                        <p className="m">
                          <span title={c.author.email}>{c.author.name}</span>
                          {c.committer.name !== c.author.name ? ` and ${c.committer.name}` : ""} ·{" "}
                          <time dateTime={c.committer.at} title={stamp(c.committer.at)}>
                            {agoPhrase(c.committer.at)}
                          </time>
                          {c.parents.length > 1 ? " · merge" : ""}
                          {c.signature ? (
                            <>
                              {" · "}
                              <SigBadge commit={c} />
                            </>
                          ) : null}
                        </p>
                      </div>
                      {run ? (
                        <Link className="cr-strip" href={runPath(o, n, run.number)} aria-label={`Run #${run.number}`}>
                          <St kind={runKind(run)} />
                          <Strip run={run} />
                        </Link>
                      ) : null}
                      <Link className="sha mono" href={treePath(o, n, c.sha)} title="Browse the files at this commit">
                        {c.short_sha}
                      </Link>
                      <button type="button" className="iconbtn" data-copy={c.sha} data-copy-msg="Commit sha copied." aria-label="Copy the full sha">
                        <Ico n="copy" />
                      </button>
                    </div>
                  );
                })}
              </div>
            </div>
          ))}
        </div>
      )}
      {paged || olderHref ? (
        <nav className="pager" aria-label="Pages">
          {paged ? (
            <Link className="btn ghost sm" href={first}>
              Newest
            </Link>
          ) : null}
          {olderHref ? (
            <Link className="btn ghost sm" href={olderHref}>
              Older
              <Ico n="chevR" />
            </Link>
          ) : null}
        </nav>
      ) : null}
    </CodePage>
  );
}
