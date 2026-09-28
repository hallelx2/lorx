// /{owner}/{repo}/actions: a repository's runs, as the design's actions screen draws them, from
// the API. The numbers at the top are read from the latest 100 runs and say so. Filters are
// links (status, workflow, branch) so the server does the filtering and the URL can be shared;
// the text box filters the rows on the page.
import Link from "next/link";
import { actionsPath, commitPath, repoRunnersPath, runPath, workflowsPath } from "@/lib/paths";
import { CodePage } from "@/module/code/components/CodePage";
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import type { Repo } from "@/module/code/data.server";
import type { RunsPage, RunsQuery, StatusFilter } from "../data.server";
import { ago, duration, elapsed, finished, iconClass, iconOf, lookOf, median, shortSha, statusWord, triggerWord, type Run } from "../format";
import css from "../styles";
import { PollWhileActive, RowFilter } from "../client/Live";
import { RowMenuActions, RunNow } from "../client/RunActions";

export type RunsViewProps = {
  repo: Repo;
  page: RunsPage;
  recent: Run[];
  query: RunsQuery;
  now: number;
};

const TRIGGER_WORD: Record<NonNullable<RunsQuery["trigger"]>, string> = {
  push: "a push",
  manual: "hand",
  schedule: "the schedule",
  change_request: "a change request",
};

const TABS: [StatusFilter | undefined, string][] = [
  [undefined, "All"],
  ["failed", "Failed"],
  ["running", "Running"],
  ["queued", "Queued"],
  ["passed", "Passed"],
];

export function RunsView({ repo, page, recent, query, now }: RunsViewProps) {
  const owner = repo.owner.username;
  const name = repo.name;
  const canRun = repo.viewer.can.includes("push");
  const admin = repo.viewer.can.includes("admin");
  const workflows = [...new Set(recent.map((r) => r.workflow))].sort();
  const counts = new Map(workflows.map((w) => [w, recent.filter((r) => r.workflow === w).length]));
  const href = (q: Partial<RunsQuery>) => {
    const next = { ...query, ...q, before: undefined };
    const sp = new URLSearchParams();
    if (next.workflow) sp.set("workflow", next.workflow);
    if (next.status) sp.set("status", next.status);
    if (next.branch) sp.set("branch", next.branch);
    if (next.trigger) sp.set("trigger", next.trigger);
    const s = sp.toString();
    return `${actionsPath(owner, name)}${s ? `?${s}` : ""}`;
  };
  const olderHref = () => {
    const sp = new URLSearchParams();
    if (query.workflow) sp.set("workflow", query.workflow);
    if (query.status) sp.set("status", query.status);
    if (query.branch) sp.set("branch", query.branch);
    if (query.trigger) sp.set("trigger", query.trigger);
    if (page.nextBefore != null) sp.set("before", String(page.nextBefore));
    return `${actionsPath(owner, name)}?${sp}`;
  };

  // Runs stuck in the queue: nothing has taken them for over two minutes.
  const stuck = recent.filter((r) => r.status === "queued" && now - Date.parse(r.created_at) > 120_000);
  const active = page.runs.some((r) => !finished(r.status)) || recent.some((r) => !finished(r.status));

  return (
    <CodePage repo={repo} tab="actions" extraCss={css}>
      <div className="split-l">
        <nav className="snav sticky" aria-label="Workflows" data-od-id="actions-nav">
          <div className="grp">Runs</div>
          <Link href={href({ workflow: undefined })} aria-current={!query.workflow ? "page" : undefined}>
            <svg>
              <use href="#i-actions" />
            </svg>
            All runs
            {recent.length ? <span className="n">{recent.length === 100 ? "100+" : recent.length}</span> : null}
          </Link>
          {workflows.map((w) => (
            <Link key={w} href={href({ workflow: w })} aria-current={query.workflow === w ? "page" : undefined}>
              <svg>
                <use href="#d-file" />
              </svg>
              {w}
              <span className="n">{counts.get(w)}</span>
            </Link>
          ))}
          <div className="grp">Manage</div>
          <Link href={workflowsPath(owner, name)}>
            <svg>
              <use href="#d-template" />
            </svg>
            Workflows
          </Link>
          {admin ? (
            <Link href={repoRunnersPath(owner, name)}>
              <svg>
                <use href="#i-runner" />
              </svg>
              Runners
            </Link>
          ) : null}
        </nav>

        <div style={{ minWidth: 0 }}>
          <div className="ph">
            <div>
              <h1>{query.workflow ?? "All runs"}</h1>
              <p>
                {query.workflow
                  ? `Runs of .lorx/actions/${query.workflow}.yml in ${owner}/${name}.`
                  : `Every push and hand-started run of ${owner}/${name}.`}
              </p>
            </div>
            <div className="acts">
              {canRun && recent.length ? (
                <RunNow owner={owner} repo={name} workflow={query.workflow} branch={repo.default_branch} />
              ) : null}
              <Link href={workflowsPath(owner, name)} className="btn btn-dark btn-s">
                <svg>
                  <use href="#d-template" />
                </svg>
                Workflows
              </Link>
            </div>
          </div>

          {stuck.length ? (
            <div className="notice warn" role="status">
              <svg>
                <use href="#d-clock" />
              </svg>
              <div>
                <b>
                  {stuck.length === 1 ? "1 run is" : `${stuck.length} runs are`} waiting for a runner.
                </b>{" "}
                No runner with the labels these jobs ask for has taken them.{" "}
                {admin ? (
                  <>
                    Register one under <Link href={repoRunnersPath(owner, name)}>Settings → Runners</Link>, then run{" "}
                    <code>bit runner run</code> on that machine.
                  </>
                ) : (
                  <>An admin of {owner}/{name} can register one under Settings → Runners.</>
                )}
              </div>
            </div>
          ) : null}

          {recent.length ? <Stats recent={recent} now={now} /> : null}

          {recent.length ? (
            <div className="toolbar">
              <RowFilter placeholder="Filter by run number, branch, commit or actor" />
              <div className="seg2" role="tablist" aria-label="Status">
                {TABS.map(([s, label]) => (
                  <Link key={label} role="tab" aria-selected={query.status === s} href={href({ status: s })}>
                    {label}
                  </Link>
                ))}
              </div>
            </div>
          ) : null}

          {query.branch || query.trigger ? (
            <p className="muted" style={{ fontSize: "13.5px", margin: "0 0 12px" }}>
              {query.branch ? (
                <>
                  On <code>{query.branch}</code> · <Link href={href({ branch: undefined })}>all branches</Link>
                </>
              ) : null}
              {query.branch && query.trigger ? " · " : null}
              {query.trigger ? (
                <>
                  Started by {TRIGGER_WORD[query.trigger]} · <Link href={href({ trigger: undefined })}>all triggers</Link>
                </>
              ) : null}
            </p>
          ) : null}

          <section className="box rows" data-od-id="run-list">
            {page.runs.length ? (
              page.runs.map((r) => (
                <RunRow
                  key={r.number}
                  run={r}
                  owner={owner}
                  repo={name}
                  now={now}
                  canRun={canRun}
                  branchHref={r.branch ? href({ branch: r.branch }) : null}
                  triggerHref={href({ trigger: r.trigger as RunsQuery["trigger"] })}
                />
              ))
            ) : (
              <Empty owner={owner} repo={name} filtered={!!(query.status || query.workflow || query.branch || query.trigger || query.before)} canRun={canRun} />
            )}
            <div className="empty" data-no-match="" hidden>
              <b>No runs on this page match</b>Change the filter, or look at older runs.
            </div>
          </section>

          {page.nextBefore != null && page.runs.length ? (
            <div className="pager">
              <Link className="btn btn-ghost btn-s" href={olderHref()}>
                Older runs
              </Link>
            </div>
          ) : null}
        </div>
      </div>
      {canRun ? <StepUpDialog /> : null}
      <PollWhileActive active={active} />
    </CodePage>
  );
}

function RunRow({
  run,
  owner,
  repo,
  now,
  canRun,
  branchHref,
  triggerHref,
}: {
  run: Run;
  owner: string;
  repo: string;
  now: number;
  canRun: boolean;
  branchHref: string | null;
  triggerHref: string;
}) {
  const look = lookOf(run.status);
  const took = elapsed(run.started_at, run.finished_at, now);
  const text = [run.number, run.workflow, run.branch, run.commit, run.actor, run.trigger, run.status].filter(Boolean).join(" ").toLowerCase();
  return (
    <div className="rrow" data-run-row="" data-text={text}>
      <svg className={iconClass(look)} aria-label={statusWord(run.status)}>
        <use href={`#${iconOf(look)}`} />
      </svg>
      <div className="t">
        <Link href={runPath(owner, repo, run.number)}>
          {run.workflow} #{run.number}
          {run.attempt > 1 ? <span className="muted" style={{ fontWeight: 400 }}> · attempt {run.attempt}</span> : null}
        </Link>
        <div className="sub">
          <b>{statusWord(run.status)}</b>
          <Link href={triggerHref} title="Only runs started this way">
            {triggerWord(run)}
          </Link>
          <Link href={commitPath(owner, repo, run.commit)}>
            <code>{shortSha(run.commit)}</code>
          </Link>
          {run.actor ? <span>by {run.actor}</span> : null}
          {run.status === "error" && run.problems.length ? (
            <span>
              {run.problems.length} problem{run.problems.length === 1 ? "" : "s"} in the workflow
            </span>
          ) : null}
        </div>
      </div>
      <div className="br">{run.branch ? <Link href={branchHref ?? "#"}><code>{run.branch}</code></Link> : null}</div>
      <div className="when">
        <b>{run.status === "queued" ? "queued" : duration(took)}</b>
        {ago(run.created_at, now)}
      </div>
      <div className="dd">
        <button className="icon-btn sm" data-dd={`rm-${run.number}`} aria-label="Run actions" aria-expanded="false">
          <svg>
            <use href="#d-dots" />
          </svg>
        </button>
        <div className="menu" id={`rm-${run.number}`} hidden>
          {canRun ? <RowMenuActions owner={owner} repo={repo} run={run.number} status={run.status} /> : null}
          <Link href={runPath(owner, repo, run.number)}>
            <svg>
              <use href="#d-file" />
            </svg>
            View logs
          </Link>
        </div>
      </div>
    </div>
  );
}

function Stats({ recent, now }: { recent: Run[]; now: number }) {
  const week = recent.filter((r) => now - Date.parse(r.created_at) < 7 * 86400_000);
  const lastWeek = recent.filter((r) => {
    const age = now - Date.parse(r.created_at);
    return age >= 7 * 86400_000 && age < 14 * 86400_000;
  });
  const done = recent.filter((r) => ["passed", "failed"].includes(r.status));
  const times = done.map((r) => elapsed(r.started_at, r.finished_at, now)).filter((x): x is number => x != null);
  const waits = recent
    .filter((r) => r.started_at)
    .map((r) => elapsed(r.created_at, r.started_at, now))
    .filter((x): x is number => x != null);
  const passRate = done.length ? Math.round((done.filter((r) => r.status === "passed").length / done.length) * 100) : null;
  const sorted = [...times].sort((a, b) => a - b);
  const p95 = sorted.length ? sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))] : null;
  const capped = recent.length === 100;
  const weekCount = capped && week.length === 100 ? "100+" : String(week.length);
  let trend = "";
  if (lastWeek.length && !capped) {
    const pct = Math.round(((week.length - lastWeek.length) / lastWeek.length) * 100);
    trend = `${pct >= 0 ? "+" : ""}${pct}% on last week`;
  } else trend = week.length === recent.length ? "all recent runs" : `of the latest ${recent.length}`;

  return (
    <section className="box kpis" data-od-id="actions-stats">
      <div className="kpi">
        <span>Runs this week</span>
        <b>{weekCount}</b>
        <small>{trend}</small>
      </div>
      <div className="kpi">
        <span>Median run</span>
        <b>{duration(median(times))}</b>
        <small>{p95 != null ? `p95 ${duration(p95)}` : "no finished runs yet"}</small>
      </div>
      <div className="kpi">
        <span>Median start</span>
        <b>{duration(median(waits))}</b>
        <small>{waits.length ? "from push to a runner" : "no run has started yet"}</small>
      </div>
      <div className="kpi">
        <span>Pass rate</span>
        <b>{passRate == null ? "—" : `${passRate}%`}</b>
        <small>{done.length ? `of ${done.length} finished run${done.length === 1 ? "" : "s"}` : "none finished yet"}</small>
      </div>
    </section>
  );
}

function Empty({ owner, repo, filtered, canRun }: { owner: string; repo: string; filtered: boolean; canRun: boolean }) {
  if (filtered) {
    return (
      <div className="empty">
        <b>No runs match</b>
        <Link href={actionsPath(owner, repo)}>Show all runs</Link>
      </div>
    );
  }
  return (
    <div className="empty">
      <b>No runs yet</b>
      Add a workflow at <code>.lorx/actions/ci.yml</code> and push: every push runs it.{" "}
      {canRun ? (
        <>
          Try it first with <code>bit run</code>, and check it with <code>bit ci check</code>.
        </>
      ) : null}{" "}
      <Link href={workflowsPath(owner, repo)}>How workflows work</Link>
    </div>
  );
}
