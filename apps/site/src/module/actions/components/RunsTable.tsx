// The runs ledger every page draws: one row per run with its outcome, what it was for, what
// started it, a square per job, how many steps came from the cache and how long it took. A row
// opens to show its jobs by level and why any were left out.
import Link from "next/link";
import { crPath, runPath } from "@/lib/paths";
import { Ico, type Glyph } from "@/module/app/components/Ico";
import { kindOf, runKind, St, Strip, type Kind } from "@/module/app/components/State";
import { elapsed, finished, shortSha, statusWord, type Run } from "../format";

/** `1m 18s`, `0m 06s`, `<1s`: the ledger's clock, so a column of times lines up. */
export function clock(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return "";
  const s = Math.round(seconds);
  if (s === 0 && seconds > 0) return "<1s";
  if (s >= 3600) return `${Math.floor(s / 3600)}h ${String(Math.floor((s % 3600) / 60)).padStart(2, "0")}m`;
  return `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, "0")}s`;
}

const SOURCE: Record<string, [Glyph, string]> = {
  push: ["commit", "push"],
  change_request: ["cr", "CR"],
  github: ["github", "GitHub"],
  mcp: ["bot", "agent · MCP"],
  manual: ["user", "by hand"],
  schedule: ["clock", "schedule"],
};

/** What started a run. A change request's number links to it. */
export function Src({ run, owner, repo }: { run: Pick<Run, "source">; owner: string; repo: string }) {
  const { kind, change_request: cr, github_pull_request: pr } = run.source;
  const [icon, word] = SOURCE[kind] ?? ["runs", kind];
  if (kind === "change_request" && cr)
    return (
      <Link className="src" href={crPath(owner, repo, cr)}>
        <Ico n={icon} />
        CR #{cr}
      </Link>
    );
  return (
    <span className="src">
      <Ico n={icon} />
      {kind === "github" && pr ? `GitHub PR #${pr}` : word}
    </span>
  );
}

/** What a run was for: its commit's subject, or the commit when there is none. */
export const runTitle = (run: Pick<Run, "title" | "commit">) => run.title || shortSha(run.commit);

const XJ: Record<Kind, string> = { passed: "xj r", cached: "xj c", failed: "xj f", running: "xj q", queued: "xj q", out: "xj o" };

/** A run's jobs by level, and the jobs its trigger left out, with the reason for each. */
export function JobLevels({ run }: { run: Pick<Run, "jobs_summary" | "left_out"> }) {
  const levels = new Map<number, Run["jobs_summary"]>();
  for (const j of run.jobs_summary) levels.set(j.level, [...(levels.get(j.level) ?? []), j]);
  return (
    <>
      <div className="xg">
        {[...levels].sort(([a], [b]) => a - b).map(([level, jobs]) => (
          <div className="xl" key={level}>
            {jobs.map((j) => (
              <span className={XJ[kindOf(j.status)]} key={j.key}>
                {j.key}
                <em>{statusWord(j.status).toLowerCase()}</em>
              </span>
            ))}
          </div>
        ))}
        {run.left_out.length ? (
          <div className="xl">
            {run.left_out.map((j) => (
              <span className="xj o" key={j.job}>
                {j.job}
                <em>left out</em>
              </span>
            ))}
          </div>
        ) : null}
      </div>
      {run.left_out.length ? <p className="xr">{run.left_out.map((j) => `${j.job} left out · ${j.reason}`).join("  ·  ")}</p> : null}
    </>
  );
}

export type RunRow = { run: Run; owner: string; repo: string };

export function RunsTable({
  rows,
  now,
  showRepo = false,
  cachedLabel = "Cached",
  expand = false,
  menu,
}: {
  rows: RunRow[];
  now: number;
  showRepo?: boolean;
  cachedLabel?: string;
  /** Whether a row opens to its jobs; the newest starts open. */
  expand?: boolean;
  /** Extra cell at the end of a row: its actions. */
  menu?: (row: RunRow) => React.ReactNode;
}) {
  const cols = 6 + (menu ? 1 : 0);
  return (
    <div className="ledger-w">
      <table className="ledger" data-runs="">
        <thead>
          <tr>
            <th style={{ width: 40 }}>
              <span className="sr-only">Outcome</span>
            </th>
            <th>Run</th>
            <th className="hide-m">Trigger</th>
            <th className="hide-m">Graph</th>
            <th className="hide-m" style={{ textAlign: "right" }}>
              {cachedLabel}
            </th>
            <th style={{ textAlign: "right" }}>Time</th>
            {menu ? (
              <th style={{ width: 44 }}>
                <span className="sr-only">Actions</span>
              </th>
            ) : null}
          </tr>
        </thead>
        <tbody>
          {rows.map((row, i) => (
            <Row open={i === 0} key={`${row.owner}/${row.repo}#${row.run.number}`} row={row} now={now} showRepo={showRepo} expand={expand} cols={cols} menu={menu} />
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Row({ row, open, now, showRepo, expand, cols, menu }: { row: RunRow; open: boolean; now: number; showRepo: boolean; expand: boolean; cols: number; menu?: (row: RunRow) => React.ReactNode }) {
  const { run, owner, repo } = row;
  const took = elapsed(run.started_at, run.finished_at, now);
  const id = `x-${owner}-${repo}-${run.number}`.replace(/[^\w-]/g, "_");
  const canExpand = expand && run.jobs_summary.length + run.left_out.length > 0;
  const text = [owner, repo, run.workflow, `#${run.number}`, run.title, run.branch, run.commit, run.actor, run.status].filter(Boolean).join(" ").toLowerCase();
  const kind = runKind(run);
  return (
    <>
      <tr data-run-row="" data-text={text} className={canExpand && open ? "opened" : undefined}>
        <td>
          <St kind={kind} label={kind === "cached" ? "Passed, every step from the cache" : statusWord(run.status)} />
        </td>
        <td className="t">
          <Link href={runPath(owner, repo, run.number)} title={runTitle(run)}>
            {runTitle(run)}
          </Link>
          <div className="m">
            {showRepo ? `${repo} · ` : ""}
            {run.workflow} #{run.number}
            {run.branch ? ` · ${run.branch}` : ""}
            {run.attempt > 1 ? ` · attempt ${run.attempt}` : ""}
            {canExpand ? (
              <button type="button" className="xbtn" data-expand={id} aria-expanded={open} aria-controls={id} aria-label={`Show the jobs of ${run.workflow} #${run.number}`}>
                <Ico n="chevR" />
              </button>
            ) : null}
          </div>
        </td>
        <td className="hide-m">
          <Src run={run} owner={owner} repo={repo} />
        </td>
        <td className="hide-m">
          <Strip run={run} />
        </td>
        <td className="num hide-m">{run.steps ? `${run.steps_cached}/${run.steps}` : ""}</td>
        <td className="num">{clock(took) || (finished(run.status) ? "" : "queued")}</td>
        {menu ? <td>{menu(row)}</td> : null}
      </tr>
      {canExpand ? (
        <tr className="exp" id={id} hidden={!open}>
          <td></td>
          <td colSpan={cols - 1}>
            <JobLevels run={run} />
          </td>
        </tr>
      ) : null}
    </>
  );
}

export function Legend({ note }: { note?: string }) {
  return (
    <div className="legend" style={{ marginTop: 14 }}>
      <span>
        <i style={{ background: "var(--ink)" }} />
        ran
      </span>
      <span>
        <i className="c" />
        cached
      </span>
      <span>
        <i className="o" />
        left out
      </span>
      <span>
        <i style={{ background: "var(--red)", borderColor: "var(--red)" }} />
        failed
      </span>
      {note ? <span className="legend-n">{note}</span> : null}
    </div>
  );
}
