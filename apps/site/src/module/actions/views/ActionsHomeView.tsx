// /actions: runs across the account's repositories (HAL-1727, HAL-1749). The API lists runs per
// repository, so this merges each one's latest 100 and says where that was not everything.
import Link from "next/link";
import { LiveRefresh } from "@/components/LiveRefresh";
import { actionsPath, connectGithubPath, newRepoPath } from "@/lib/paths";
import { AppPage, PageHead } from "@/module/app/components/AppPage";
import { RunsEmptyArt } from "@/module/app/components/Art";
import { Ico } from "@/module/app/components/Ico";
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import { RowFilter } from "../client/Live";
import { RowMenu } from "../components/RowMenu";
import { Legend, RunsTable, type RunRow } from "../components/RunsTable";
import { StuckNotice } from "../components/StuckNotice";
import type { RepoRuns, StatusFilter } from "../data.server";
import { finished, RUN_KINDS } from "../format";
import { stuckRuns } from "../stats";

/** Rows shown at most: each repository's own page has the rest. */
const SHOW = 50;
/** Repositories followed live: the API allows a client 100 topics. */
const LIVE_TOPICS = 100;

export type ActionsQuery = { repo?: string; status?: StatusFilter };

const STATUSES: [StatusFilter | undefined, string][] = [
  [undefined, "All"],
  ["running", "Running"],
  ["queued", "Queued"],
  ["failed", "Failed"],
];

export function ActionsHomeView({ repos, query, now }: { repos: RepoRuns[]; query: ActionsQuery; now: number }) {
  const full = (r: RepoRuns) => `${r.owner}/${r.name}`;
  const chosen = query.repo ? repos.find((r) => full(r).toLowerCase() === query.repo!.toLowerCase()) : undefined;
  const unmatched = !!query.repo && !chosen;
  const scope = unmatched ? [] : chosen ? [chosen] : repos;
  const rows: (RunRow & { canRun: boolean })[] = scope
    .flatMap((r) => r.runs.map((run) => ({ run, owner: r.owner, repo: r.name, canRun: r.canRun })))
    .sort((a, b) => Date.parse(b.run.created_at) - Date.parse(a.run.created_at));
  const matching = rows.filter((r) => !query.status || r.run.status === query.status);
  const shown = matching.slice(0, SHOW);
  const count = (s: StatusFilter) => rows.filter((r) => r.run.status === s).length;
  const unreadable = repos.filter((r) => r.failed);
  const withRuns = repos.filter((r) => r.runs.length);
  const without = repos.filter((r) => !r.runs.length && !r.failed);
  const active = rows.some((r) => !finished(r.run.status));
  const href = (q: Partial<ActionsQuery>) => {
    const next = { ...query, ...q };
    const sp = new URLSearchParams();
    if (next.repo) sp.set("repo", next.repo);
    if (next.status) sp.set("status", next.status);
    const s = sp.toString();
    return `/actions${s ? `?${s}` : ""}`;
  };
  const topics = scope.slice(0, LIVE_TOPICS).map((r) => `repo:${full(r)}`);
  const empty = !withRuns.length && !unmatched;

  return (
    <AppPage page="runs">
      <PageHead title="All runs" sub={`Across ${repos.length} ${repos.length === 1 ? "repository" : "repositories"}`} />
      <StuckNotice count={stuckRuns(rows.map((r) => r.run), now).length}>
        Add one under <Link href="/settings/runners">Runners</Link>: it serves all your repositories.
      </StuckNotice>
      {unreadable.length ? (
        <div className="note bad" role="status" style={{ marginBottom: 14 }}>
          <Ico n="warn" />
          <div>
            <b>Couldn&apos;t read the runs of {unreadable.map(full).join(", ")}.</b> They are left out below. Reload to try again.
          </div>
        </div>
      ) : null}
      {empty ? (
        <section className="panel grid-bg empty-art" data-od-id="run-list">
          <div className="art">
            <RunsEmptyArt />
          </div>
          <div>
            <h2>No runs yet</h2>
            <p>Add a workflow at .lorx/actions/ci.yml and push. Or try it on your machine first, with the same engine.</p>
            <div className="code" style={{ marginBottom: 10 }}>
              <span className="p">$</span> bit run
              <button type="button" className="cp" data-copy="bit run" data-copy-msg="Command copied.">
                Copy
              </button>
            </div>
            <div className="acts">
              <Link className="btn sm" href={connectGithubPath()}>
                Connect GitHub
              </Link>
              {repos.length ? null : (
                <Link className="btn ghost sm" href={newRepoPath()}>
                  Create a repository
                </Link>
              )}
            </div>
          </div>
        </section>
      ) : (
        <>
          <section className="panel" data-od-id="run-list">
            <div className="panel-h filt">
              <nav className="seg" aria-label="Status">
                {STATUSES.map(([s, label]) => (
                  <Link key={label} className={query.status === s ? "on" : undefined} href={href({ status: s })} aria-current={query.status === s ? "true" : undefined}>
                    {label}
                    {s && count(s) ? <span className="mono"> {count(s)}</span> : null}
                  </Link>
                ))}
              </nav>
              {withRuns.length > 1 || query.repo ? (
                <div className="dd">
                  <button type="button" className="src" data-dd="m-repo" aria-expanded="false">
                    Repository <b>{chosen?.name ?? (unmatched ? query.repo : "all")}</b>
                    <Ico n="chevD" />
                  </button>
                  <div className="menu" id="m-repo" hidden>
                    <Link className="mi" href={href({ repo: undefined })}>
                      All repositories
                    </Link>
                    {withRuns.map((r) => (
                      <Link key={full(r)} className="mi" href={href({ repo: full(r) })}>
                        {r.name}
                      </Link>
                    ))}
                  </div>
                </div>
              ) : null}
              <div className="r">
                <RowFilter placeholder="Filter" />
              </div>
            </div>
            {shown.length ? (
              <RunsTable rows={shown} now={now} showRepo={!chosen} cachedLabel="Steps cached" expand menu={(row) => <RowMenu {...row} canRun={(row as (typeof shown)[number]).canRun} />} />
            ) : unmatched ? (
              <div className="none">
                <b>No runs for {query.repo}</b>
                It has no runs yet, or it isn&apos;t one of your repositories. <Link href={href({ repo: undefined })}>Show all runs</Link>
              </div>
            ) : (
              <div className="none">
                <b>No runs match</b>
                <Link href={href({ status: undefined })}>Show all runs</Link>
              </div>
            )}
            <div className="none" data-no-match="" hidden>
              <b>No runs on this page match</b>
              Change the filter.
            </div>
          </section>
          <Legend note="one square per job · grouped by level" />
          {matching.length > SHOW ? <p className="faint-note">The latest {SHOW} runs read. Open a repository for all of its runs.</p> : null}
          {without.length && !chosen ? (
            <p className="faint-note">
              {without.length} {without.length === 1 ? "repository has" : "repositories have"} no runs yet:{" "}
              {without.slice(0, 6).map((r, i) => (
                <span key={full(r)}>
                  {i ? ", " : ""}
                  <Link href={actionsPath(r.owner, r.name)}>{r.name}</Link>
                </span>
              ))}
              {without.length > 6 ? ` and ${without.length - 6} more` : ""}.
            </p>
          ) : null}
        </>
      )}
      {scope.some((r) => r.canRun) ? <StepUpDialog /> : null}
      <LiveRefresh topics={topics} kinds={RUN_KINDS} active={active} fallbackEvery={30_000} alsoPoll={scope.length > LIVE_TOPICS} />
    </AppPage>
  );
}
