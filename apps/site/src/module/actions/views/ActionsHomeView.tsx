// /actions?repo=owner/name&status=: the Actions dashboard across every repository of the account,
// in the design's layout (sidebar, numbers, status tabs, filter, run rows). The API lists runs
// per repository, so this reads each repository's latest 100 runs and merges them; each row
// names its repository. A repository's own page (/{owner}/{repo}/actions) has the rest: its
// workflows, branch and trigger filters, and paging past the latest 100.
import Link from "next/link";
import repoCss from "@/module/app/styles/repo";
import { AppPageBehaviors } from "@/module/app/behaviors/AppPageBehaviors";
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import { actionsPath, newRepoPath } from "@/lib/paths";
import type { RepoRuns, StatusFilter } from "../data.server";
import { finished, type Run, RUN_KINDS } from "../format";
import css from "../styles";
import { LiveRefresh } from "@/components/LiveRefresh";
import { RowFilter } from "../client/Live";
import { RunNow } from "../client/RunActions";
import { completeSince, cutOffRecently, RunRow, Stats, StatusTabs, StuckNotice, stuckRuns } from "../components/RunParts";

export type ActionsHomeQuery = { repo?: string; status?: StatusFilter };

type Props = { repos: RepoRuns[]; query: ActionsHomeQuery; now: number };

/** How many rows the page shows; a repository's own page pages through the rest. */
const SHOW = 50;

const STATUS_OF: Record<StatusFilter, (r: Run) => boolean> = {
  failed: (r) => r.status === "failed",
  running: (r) => r.status === "running",
  queued: (r) => r.status === "queued",
  passed: (r) => r.status === "passed",
  cancelled: (r) => r.status === "cancelled",
  error: (r) => r.status === "error",
};

export function ActionsHomeView({ repos, query, now }: Props) {
  const withRuns = repos.filter((r) => r.runs.length);
  // One stream's worth of repositories (50), the most recently run first: a client may only hold
  // so many streams, and an account with more repositories than that has the rest refreshed every
  // 30 s instead.
  const readableRepos = repos.filter((r) => !r.failed);
  const lastRun = (r: RepoRuns) => r.runs.reduce((t, run) => Math.max(t, Date.parse(run.created_at)), 0);
  const liveTopics = [...readableRepos]
    .sort((a, b) => lastRun(b) - lastRun(a))
    .slice(0, 50)
    .map((r) => `repo:${r.owner}/${r.name}`);
  // Repositories whose runs could not be read are named, not filed under "no runs yet".
  const unreadable = repos.filter((r) => r.failed);
  const without = repos.filter((r) => !r.runs.length && !r.failed);
  const chosen = query.repo ? withRuns.find((r) => `${r.owner}/${r.name}` === query.repo) : undefined;
  // A ?repo= that names no repository with runs here shows that, not everything under its URL.
  const unmatched = !!query.repo && !chosen;
  const scope = chosen ? [chosen] : unmatched ? [] : withRuns;
  type Tagged = { run: Run; repo: RepoRuns };
  const all: Tagged[] = scope
    .flatMap((repo) => repo.runs.map((run) => ({ run, repo })))
    .sort((a, b) => Date.parse(b.run.created_at) - Date.parse(a.run.created_at));
  const shown = (query.status ? all.filter((t) => STATUS_OF[query.status as StatusFilter](t.run)) : all).slice(0, SHOW);
  const allRuns = all.map((t) => t.run);
  const stuck = stuckRuns(allRuns, now);
  const canRunAny = scope.some((r) => r.canRun);
  const href = (q: Partial<ActionsHomeQuery>) => {
    const next = { ...query, ...q };
    const sp = new URLSearchParams();
    if (next.repo) sp.set("repo", next.repo);
    if (next.status) sp.set("status", next.status);
    const s = sp.toString();
    return `/actions${s ? `?${s}` : ""}`;
  };
  const total = withRuns.reduce((n, r) => n + r.runs.length, 0);

  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: repoCss + css }} />
      <main id="main" className="wrap page">
        <div className="split-l">
          <nav className="snav sticky" aria-label="Repositories" data-od-id="actions-nav">
            <div className="grp">Runs</div>
            <Link href={href({ repo: undefined })} aria-current={!chosen ? "page" : undefined}>
              <svg>
                <use href="#i-actions" />
              </svg>
              All runs
              {total ? <span className="n">{total}</span> : null}
            </Link>
            {withRuns.map((r) => (
              <Link key={`${r.owner}/${r.name}`} href={href({ repo: `${r.owner}/${r.name}` })} aria-current={chosen === r ? "page" : undefined}>
                <svg>
                  <use href="#i-repo" />
                </svg>
                {r.name}
                <span className="n">{r.runs.length === 100 ? "100+" : r.runs.length}</span>
              </Link>
            ))}
            <div className="grp">Manage</div>
            {chosen ? (
              <Link href={actionsPath(chosen.owner, chosen.name)}>
                <svg>
                  <use href="#d-template" />
                </svg>
                Workflows and all runs
              </Link>
            ) : null}
            <Link href="/settings/runners">
              <svg>
                <use href="#i-runner" />
              </svg>
              Runners
            </Link>
          </nav>

          <div style={{ minWidth: 0 }}>
            <div className="ph">
              <div>
                <h1>{chosen ? chosen.name : unmatched ? query.repo : "All runs"}</h1>
                <p>
                  {chosen
                    ? `Every push and hand-started run of ${chosen.owner}/${chosen.name}.`
                    : `Every push and hand-started run across your ${withRuns.length === 1 ? "repository" : `${withRuns.length} repositories`} with workflows.`}
                </p>
              </div>
              <div className="acts">
                {chosen && chosen.canRun ? <RunNow owner={chosen.owner} repo={chosen.name} branch={chosen.defaultBranch} /> : null}
                {chosen ? (
                  <Link href={actionsPath(chosen.owner, chosen.name)} className="btn btn-dark btn-s">
                    <svg>
                      <use href="#d-template" />
                    </svg>
                    Open repository actions
                  </Link>
                ) : null}
              </div>
            </div>

            <StuckNotice count={stuck.length}>
              Register one under <Link href="/settings/runners">Settings → Runners</Link> (it serves all your repositories), then run{" "}
              <code>bit runner run</code> on that machine.
            </StuckNotice>

            {unreadable.length ? (
              <div className="notice warn" role="status">
                <svg>
                  <use href="#d-fail" />
                </svg>
                <div>
                  <b>
                    Couldn&apos;t read the runs of {unreadable.map((r) => `${r.owner}/${r.name}`).join(", ")}.
                  </b>{" "}
                  They are left out of the numbers and the list below. Reload to try again.
                </div>
              </div>
            ) : null}

            {allRuns.length ? (
              <Stats
                recent={allRuns}
                now={now}
                capped={scope.some((r) => cutOffRecently(r.runs, now))}
                // Complete only from the latest point any repository was cut off at.
                since={Math.max(-Infinity, ...scope.map((r) => completeSince(r.runs) ?? -Infinity))}
              />
            ) : null}

            {allRuns.length ? (
              <div className="toolbar">
                <RowFilter placeholder="Filter by repository, run number, branch, commit or actor" />
                <StatusTabs current={query.status} hrefFor={(s) => href({ status: s })} />
              </div>
            ) : null}

            <section className="box rows" data-od-id="run-list">
              {shown.length ? (
                shown.map(({ run, repo }) => (
                  <RunRow
                    key={`${repo.owner}/${repo.name}#${run.number}`}
                    run={run}
                    owner={repo.owner}
                    repo={repo.name}
                    now={now}
                    canRun={repo.canRun}
                    branchHref={run.branch ? `${actionsPath(repo.owner, repo.name)}?branch=${encodeURIComponent(run.branch)}` : null}
                    triggerHref={`${actionsPath(repo.owner, repo.name)}?trigger=${encodeURIComponent(run.trigger)}`}
                    showRepo={!chosen}
                  />
                ))
              ) : unmatched ? (
                <div className="empty">
                  <b>No runs for {query.repo}</b>
                  It has no runs yet, or it isn&apos;t one of your repositories. <Link href={href({ repo: undefined })}>Show all runs</Link>
                </div>
              ) : allRuns.length ? (
                <div className="empty">
                  <b>No runs match</b>
                  <Link href={href({ status: undefined })}>Show all runs</Link>
                </div>
              ) : (
                <div className="empty">
                  <b>No runs yet</b>
                  Add a workflow at <code>.lorx/actions/ci.yml</code> in a repository and push: every push runs it.{" "}
                  {repos.length ? null : (
                    <>
                      <Link href={newRepoPath()}>Create a repository</Link> first.
                    </>
                  )}
                </div>
              )}
              <div className="empty" data-no-match="" hidden>
                <b>No runs on this page match</b>Change the filter.
              </div>
            </section>

            {all.length > SHOW && !query.status ? (
              <p className="muted" style={{ fontSize: "13.5px", marginTop: "12px" }}>
                The latest {SHOW} of {all.length} runs. Open a repository for all of its runs.
              </p>
            ) : null}

            {without.length && !chosen ? (
              <details className="box no-runs">
                <summary>
                  {without.length} {without.length === 1 ? "repository has" : "repositories have"} no runs yet
                </summary>
                <p className="muted">
                  Add <code>.lorx/actions/ci.yml</code> and push to run CI on every push. Try it first with <code>bit run</code>.
                </p>
                <ul>
                  {without.map((r) => (
                    <li key={`${r.owner}/${r.name}`}>
                      <Link href={actionsPath(r.owner, r.name)}>
                        {r.owner}/{r.name}
                      </Link>
                    </li>
                  ))}
                </ul>
              </details>
            ) : null}
          </div>
        </div>
      </main>
      {canRunAny ? <StepUpDialog /> : null}
      <AppPageBehaviors page="code" body={{ nav: "actions", rtab: "" }} />
      <LiveRefresh
        topics={liveTopics}
        kinds={RUN_KINDS}
        active={allRuns.some((r) => !finished(r.status))}
        fallbackEvery={30_000}
        alsoPoll={liveTopics.length < readableRepos.length}
      />
    </>
  );
}
