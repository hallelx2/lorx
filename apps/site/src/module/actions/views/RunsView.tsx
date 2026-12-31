// /{owner}/{repo}/actions: a repository's runs. Filters are links (status, workflow, branch,
// trigger), so the server does the filtering and the address can be shared.
import Link from "next/link";
import { LiveRefresh } from "@/components/LiveRefresh";
import { actionsPath, blobPath, repoGithubPath, repoPath, repoRunnersPath, workflowsPath } from "@/lib/paths";
import { AppPage, PageHead } from "@/module/app/components/AppPage";
import { RunsEmptyArt } from "@/module/app/components/Art";
import { Ico, type Glyph } from "@/module/app/components/Ico";
import type { Repo } from "@/module/code/data.server";
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import { RowFilter } from "../client/Live";
import { RunNow } from "../client/RunActions";
import { RowMenu } from "../components/RowMenu";
import { Legend, RunsTable } from "../components/RunsTable";
import { StuckNotice } from "../components/StuckNotice";
import type { RunsPage, RunsQuery, TriggerFilter } from "../data.server";
import { finished, RUN_KINDS, type Run } from "../format";
import { stuckRuns } from "../stats";

export type RunsViewProps = { repo: Repo; page: RunsPage; recent: Run[]; query: RunsQuery; now: number };

const SOURCES: [TriggerFilter, Glyph, string][] = [
  ["push", "commit", "push"],
  ["change_request", "cr", "CR"],
  ["github", "github", "GitHub"],
  ["manual", "user", "by hand"],
];

export function RunsView({ repo, page, recent, query, now }: RunsViewProps) {
  const owner = repo.owner.username;
  const name = repo.name;
  const canRun = repo.viewer.can.includes("push");
  const admin = repo.viewer.can.includes("admin");
  const workflows = [...new Set(recent.map((r) => r.workflow))].sort();
  const counts = (s: string) => recent.filter((r) => r.status === s).length;
  const href = (q: Partial<RunsQuery>, before?: number | null) => {
    const next = { ...query, ...q };
    const sp = new URLSearchParams();
    for (const k of ["workflow", "status", "branch", "trigger"] as const) if (next[k]) sp.set(k, next[k]);
    if (before != null) sp.set("before", String(before));
    const s = sp.toString();
    return `${actionsPath(owner, name)}${s ? `?${s}` : ""}`;
  };
  const stuck = stuckRuns(recent, now);
  const active = [...page.runs, ...recent].some((r) => !finished(r.status));
  const filtered = !!(query.status || query.workflow || query.branch || query.trigger || query.before);
  const live = <LiveRefresh topics={[`repo:${owner}/${name}`]} kinds={RUN_KINDS} active={active} fallbackEvery={30_000} />;
  const eyebrow = <Link href={repoPath(owner, name)}>{name}</Link>;

  if (!recent.length && !filtered)
    return (
      <AppPage page="runs">
        <PageHead eyebrow={eyebrow} title="Runs" />
        <NoRuns repo={repo} canPush={canRun} admin={admin} />
        {live}
      </AppPage>
    );

  const file = query.workflow ?? (workflows.length === 1 ? workflows[0] : undefined);
  const tab = (on: boolean, to: string, label: React.ReactNode) => (
    <Link className={on ? "on" : undefined} href={to} aria-current={on ? "true" : undefined}>
      {label}
    </Link>
  );
  const n = (k: number) => (k ? <span className="mono"> {k}</span> : null);
  const main = repo.default_branch;

  return (
    <AppPage page="runs">
      <PageHead
        eyebrow={eyebrow}
        title="Runs"
        acts={
          <>
            <Link className="btn ghost sm" href={file ? blobPath(owner, name, main, `.lorx/actions/${file}.yml`) : workflowsPath(owner, name)}>
              <Ico n="file" />
              {file ? `.lorx/actions/${file}.yml` : "Workflows"}
            </Link>
            {canRun && recent.length ? <RunNow owner={owner} repo={name} workflow={query.workflow} branch={main} label={`Run ${query.workflow ?? "workflows"} on ${main}`} dark /> : null}
          </>
        }
      />

      <StuckNotice count={stuck.length}>
        {admin ? (
          <>
            Add one under <Link href={repoRunnersPath(owner, name)}>Runners</Link>, or start one with <code>bit runner run</code>.
          </>
        ) : (
          <>An admin of {repo.full_name} can add one.</>
        )}
      </StuckNotice>

      <section className="panel" data-od-id="run-list">
        <div className="panel-h filt">
          <nav className="seg" aria-label="Status">
            {tab(!query.status && query.branch !== main, href({ status: undefined, branch: undefined }), "All")}
            {tab(query.status === "running", href({ status: "running" }), <>Running{n(counts("running"))}</>)}
            {counts("queued") || query.status === "queued" ? tab(query.status === "queued", href({ status: "queued" }), <>Queued{n(counts("queued"))}</>) : null}
            {tab(query.status === "failed", href({ status: "failed" }), <>Failed{n(counts("failed"))}</>)}
            {tab(query.branch === main, href({ branch: query.branch === main ? undefined : main }), main)}
          </nav>
          {workflows.length > 1 || query.workflow ? (
            <>
              <span className="src">Workflow</span>
              <nav className="seg" aria-label="Workflow">
                {query.workflow ? tab(false, href({ workflow: undefined }), "all") : null}
                {[...new Set([...workflows, ...(query.workflow ? [query.workflow] : [])])].map((w) => (
                  <Link key={w} className={query.workflow === w ? "on" : undefined} href={href({ workflow: w })} aria-current={query.workflow === w ? "true" : undefined}>
                    {w}
                  </Link>
                ))}
              </nav>
            </>
          ) : null}
          <div className="r">
            {SOURCES.map(([k, icon, label]) => (
              <Link key={k} className={query.trigger === k ? "src on" : "src"} href={href({ trigger: query.trigger === k ? undefined : k })} aria-current={query.trigger === k ? "true" : undefined}>
                <Ico n={icon} />
                {label}
              </Link>
            ))}
            <RowFilter placeholder="Filter" />
          </div>
        </div>
        {query.branch && query.branch !== main ? (
          <p className="filt-note">
            On <code>{query.branch}</code>. <Link href={href({ branch: undefined })}>All branches</Link>
          </p>
        ) : null}
        {page.runs.length ? (
          <RunsTable rows={page.runs.map((run) => ({ run, owner, repo: name }))} now={now} cachedLabel="Steps cached" expand menu={(row) => <RowMenu {...row} canRun={canRun} />} />
        ) : (
          <div className="none">
            <b>No runs match</b>
            <Link href={actionsPath(owner, name)}>Show all runs</Link>
          </div>
        )}
        <div className="none" data-no-match="" hidden>
          <b>No runs on this page match</b>
          Change the filter, or look at older runs.
        </div>
      </section>
      <Legend note="one square per job · grouped by level" />
      {query.before || page.nextBefore != null ? (
        <nav className="pager" aria-label="Pages">
          {query.before ? (
            <Link className="btn ghost sm" href={href({})}>
              Newest
            </Link>
          ) : null}
          {page.nextBefore != null && page.runs.length ? (
            <Link className="btn ghost sm" href={href({}, page.nextBefore)}>
              Older runs
            </Link>
          ) : null}
        </nav>
      ) : null}
      {canRun ? <StepUpDialog /> : null}
      {live}
    </AppPage>
  );
}

function NoRuns({ repo, canPush, admin }: { repo: Repo; canPush: boolean; admin: boolean }) {
  const owner = repo.owner.username;
  return (
    <section className="panel grid-bg empty-art" data-od-id="run-list">
      <div className="art">
        <RunsEmptyArt />
      </div>
      <div>
        <h2>No runs yet</h2>
        <p>{canPush ? "Add a workflow and push. Or try it on your machine first, with the same engine." : `Nothing has run in ${repo.full_name}.`}</p>
        {canPush ? (
          <>
            <div className="code" style={{ marginBottom: 10 }}>
              <span className="p">$</span> bit run
              <button type="button" className="cp" data-copy="bit run" data-copy-msg="Command copied.">
                Copy
              </button>
            </div>
            <div className="acts">
              <Link className="btn sm" href={workflowsPath(owner, repo.name)}>
                Add .lorx/actions/ci.yml
              </Link>
              {admin ? (
                <Link className="btn ghost sm" href={repoGithubPath(owner, repo.name)}>
                  Link a GitHub repo
                </Link>
              ) : null}
            </div>
          </>
        ) : null}
      </div>
    </section>
  );
}
