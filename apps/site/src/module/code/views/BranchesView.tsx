import Link from "next/link";
import { Ico } from "@/module/app/components/Ico";
import { St, Strip, runKind } from "@/module/app/components/State";
import { ago as shortAgo } from "@/module/app/format";
import type { Run } from "@/module/actions/format";
import { branchesPath, commitPath, comparePath, runPath, treePath } from "@/lib/paths";
import type { Ref, Repo } from "../data.server";
import { stamp } from "../format";
import { CodePage } from "../components/CodePage";

type Props = { repo: Repo; kind: "branch" | "tag"; refs: Ref[]; lastRuns: Map<string, Run>; q: string; branchCount: number; tagCount: number };

/** How far a branch is from the default one: a bar each way, four pixels a commit up to a cap. */
function Divergence({ r, base }: { r: Ref; base: string }) {
  if (r.default) return <span className="mono faint">—</span>;
  if (r.ahead == null || r.behind == null) return <span className="mono faint" title="Not counted: only the first 50 branches are">—</span>;
  if (!r.ahead && !r.behind) return <span className="mono faint">even</span>;
  const px = (n: number) => Math.min(56, n * 4);
  return (
    <span className="ab" role="img" aria-label={`${r.behind} behind and ${r.ahead} ahead of ${base}`} title={`${r.behind} behind, ${r.ahead} ahead`}>
      <em>{r.behind}</em>
      <i className="b" style={{ width: px(r.behind) }} />
      <span className="mid" />
      <i className="a" style={{ width: px(r.ahead) }} />
      <em>{r.ahead}</em>
    </span>
  );
}

export function BranchesView({ repo, kind, refs, lastRuns, q, branchCount, tagCount }: Props) {
  const o = repo.owner.username;
  const n = repo.name;
  const base = branchesPath(o, n);
  const branch = kind === "branch";
  const sorted = [...refs].sort((a, b) => Number(b.default) - Number(a.default) || (b.committed_at ?? "").localeCompare(a.committed_at ?? ""));
  return (
    <CodePage repo={repo}>
      <div className="ph sub-ph">
        <div>
          <h2>{branch ? "Branches" : "Tags"}</h2>
        </div>
        <div className="acts">
          <form className="find" method="get" action={base} role="search">
            {!branch ? <input type="hidden" name="kind" value="tag" /> : null}
            <label className="search">
              <Ico n="search" />
              <input name="q" defaultValue={q} placeholder={branch ? "Find a branch" : "Find a tag"} aria-label={branch ? "Find a branch" : "Find a tag"} />
            </label>
          </form>
          <nav className="seg" aria-label="Refs">
            <Link href={base} className={branch ? "on" : undefined} aria-current={branch ? "page" : undefined}>
              Branches {branchCount}
            </Link>
            <Link href={`${base}?kind=tag`} className={!branch ? "on" : undefined} aria-current={!branch ? "page" : undefined}>
              Tags {tagCount}
            </Link>
          </nav>
        </div>
      </div>
      <div className="panel">
        {sorted.length ? (
          <div className="ledger-w">
            <table className="ledger branches">
              <thead>
                <tr>
                  <th style={{ width: "36px" }}></th>
                  <th>{branch ? "Branch" : "Tag"}</th>
                  {branch ? (
                    <>
                      <th>Behind · ahead of {repo.default_branch}</th>
                      <th className="hide-m">Last run</th>
                      <th className="hide-m">Author</th>
                    </>
                  ) : (
                    <th>Commit</th>
                  )}
                  <th style={{ textAlign: "right" }}>Updated</th>
                </tr>
              </thead>
              <tbody>
                {sorted.map((r) => {
                  const run = lastRuns.get(r.name);
                  const notes = [r.default ? "default" : "", r.protected ? "protected" : ""].filter(Boolean).join(" · ");
                  return (
                    <tr key={r.name} data-ref={r.name}>
                      <td className="fi">
                        <Ico n={branch ? "branch" : "tag"} />
                      </td>
                      <td className="t">
                        <Link href={treePath(o, n, r.name)}>{r.name}</Link>
                        <div className="m">
                          {notes}
                          {branch && !r.default ? (
                            <Link href={comparePath(o, n, repo.default_branch, r.name)} aria-label={`Compare ${r.name} with ${repo.default_branch}`}>
                              {notes ? " · " : ""}compare
                            </Link>
                          ) : null}
                          {r.signature ? (r.signature.verified ? "signed" : "signature not verified") : null}
                        </div>
                      </td>
                      {branch ? (
                        <>
                          <td>
                            <Divergence r={r} base={repo.default_branch} />
                          </td>
                          <td className="hide-m">
                            {run ? (
                              <Link className="cr-strip" href={runPath(o, n, run.number)} aria-label={`Run #${run.number}`}>
                                <St kind={runKind(run)} />
                                <Strip run={run} />
                              </Link>
                            ) : (
                              <span className="mono faint">—</span>
                            )}
                          </td>
                          <td className="m hide-m">{r.author ?? "—"}</td>
                        </>
                      ) : (
                        <td>
                          <Link className="sha mono" href={commitPath(o, n, r.sha)}>
                            {r.sha.slice(0, 7)}
                          </Link>
                        </td>
                      )}
                      <td className="num">
                        {r.committed_at ? (
                          <time dateTime={r.committed_at} title={stamp(r.committed_at)}>
                            {shortAgo(r.committed_at)}
                          </time>
                        ) : null}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        ) : (
          <div className="code-empty">
            <b>{q ? "Nothing matches" : branch ? "No branches yet" : "No tags yet"}</b>
            {q ? `No ${branch ? "branch" : "tag"} name contains “${q}”.` : branch ? "Push one and it shows up here." : "Push a tag with git push --tags."}
          </div>
        )}
      </div>
    </CodePage>
  );
}
