// The change request's Review tab (cr-review.html): this change in numbers, what others can see,
// the walkthrough by package, the CI runs on its head, the findings with their matrix, review
// effort, and what the review cost. Everything comes from the engine's report for the request's
// merge base and head (the same report `bit review` prints) and from the runs on the head: no
// part of it is written by a model, and parts the engine can't fill yet are left out.
import Link from "next/link";
import { blobPath, reviewRulesPath, runPath } from "@/lib/paths";
import { Icon } from "@/module/app/components/Icon";
import { duration, elapsed, iconOf, lookOf, statusWord, type Job, type RunDetail } from "@/module/actions/format";
import { isReviewJob } from "../format";
import { Findings } from "../client/Findings";
import { effort, KIND_WORD, plural, sha7, visibleChanges, walkthrough, type Report, type VisibleChange } from "../format";
import type { ReviewResult } from "../data.server";

type FileLines = { path: string; additions: number; deletions: number };

type Props = {
  owner: string;
  repo: string;
  result: ReviewResult | null;
  /** Why there is no review: the head and base share no history, or the head is gone. */
  missing?: string;
  /** The CI runs on the head commit, or why they couldn't be read. */
  runs: RunDetail[] | { error: string };
  /** Per-file lines from the request's own diff, for the walkthrough. */
  files: FileLines[];
  additions?: number;
  deletions?: number;
  now: number;
};

export function CrReview({ owner, repo, result, missing, runs, files, additions, deletions, now }: Props) {
  if (missing || !result || result.error !== undefined) {
    return (
      <div className="box">
        <div className="rf-quiet">
          <Icon id={missing ? "sev-info" : "d-fail"} />
          <div>
            <b>{missing ? "Nothing to review" : "Couldn’t load the review"}</b>
            <p>{missing ?? result?.error ?? "The review didn't answer."}</p>
          </div>
        </div>
      </div>
    );
  }
  const report = result.report;
  const visible = visibleChanges(report);
  const groups = walkthrough(report);
  const rules = new Set(report.findings.map((f) => f.rule)).size;
  const migrations = visible.filter((v) => v.kind === "migration").length;
  const api = visible.filter((v) => v.kind === "public_api").length;
  const lines = new Map(files.map((f) => [f.path, f]));

  return (
    <>
      <p className="cx-numbers" aria-label="This change in numbers">
        {additions !== undefined ? (
          <span>
            <b>
              +{additions} −{deletions}
            </b>
          </span>
        ) : null}
        <span>
          <b>{report.diff.files.length}</b> files with facts that changed
        </span>
        <span>
          <b>{groups.length}</b> {groups.length === 1 ? "package" : "packages"}
        </span>
        <span>
          <b>{api}</b> public API {api === 1 ? "change" : "changes"}
        </span>
        <span>
          <b>{migrations}</b> {migrations === 1 ? "migration" : "migrations"}
        </span>
        <span>
          <b>{rules}</b> {rules === 1 ? "rule" : "rules"} hit
        </span>
        <span>
          head <b>{sha7(report.head)}</b> against <b>{sha7(report.base)}</b>
        </span>
      </p>
      <div className="cx-grid">
        <div className="cx-main">
          <Visible owner={owner} repo={repo} head={report.head} visible={visible} report={report} />
          <Walkthrough groups={groups} lines={lines} />
          <Checks owner={owner} repo={repo} runs={runs} now={now} />
          <section id="findings" aria-labelledby="h-find">
            <div className="cx-h">
              <h2 id="h-find">Findings</h2>
              <span className="note">{report.findings.length ? `${report.findings.length} from the built-in rules` : "None"}</span>
              <span className="r">
                <Link className="btn btn-ghost btn-xs" href={reviewRulesPath(owner, repo)}>
                  <Icon id="d-list" />
                  Rules
                </Link>
              </span>
            </div>
            <div className="box rf-panel">
              {report.findings.length ? (
                <Findings findings={report.findings} owner={owner} repo={repo} head={report.head} base={report.base} matrix />
              ) : (
                <div className="rf-quiet">
                  <Icon id="d-ok" />
                  <div>
                    <b className="tnum">No findings in {plural(report.files, "file")}</b>
                    <p>
                      Compared <code>{sha7(report.head)}</code> against <code>{sha7(report.base)}</code>, where it left its base.
                    </p>
                  </div>
                </div>
              )}
            </div>
          </section>
        </div>
        <Side report={report} />
      </div>
    </>
  );
}

/** What other code, clients or the database can see change: the deterministic summary. */
function Visible({ owner, repo, head, visible, report }: { owner: string; repo: string; head: string; visible: VisibleChange[]; report: Report }) {
  const by = new Map<string, VisibleChange[]>();
  for (const v of visible) by.set(v.kind, [...(by.get(v.kind) ?? []), v]);
  return (
    <section aria-labelledby="h-sum">
      <div className="cx-h">
        <h2 id="h-sum">What others can see</h2>
        <span className="note">Public API, routes, API fields, tables, columns and migrations</span>
      </div>
      <div className="box">
        {visible.length ? (
          <div className="cx-sum">
            {[...by].map(([kind, list]) => (
              <div key={kind}>
                <h3>
                  {KIND_WORD[kind] ?? kind} <span className="tnum">{list.length}</span>
                </h3>
                <ul>
                  {list.map((v, i) => (
                    <li key={i}>
                      {v.change === "added" ? "Added" : v.change === "removed" ? "Removed" : "Changed"} <code>{v.key}</code> in{" "}
                      {v.change === "removed" ? (
                        <code>{v.file}</code>
                      ) : (
                        <Link href={`${blobPath(owner, repo, head, v.file)}${v.line ? `#L${v.line}` : ""}`} className="ul">
                          <code>
                            {v.file}
                            {v.line ? `:${v.line}` : ""}
                          </code>
                        </Link>
                      )}
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </div>
        ) : (
          <div className="cx-pad" style={{ fontSize: 14, color: "var(--muted)" }}>
            Nothing other code can see changed: no public API, route, API field, table, column or migration.
          </div>
        )}
        <p className="cx-basis">
          <Icon id="d-file" />
          From the facts of {plural(report.files, "file")} at <code style={{ fontSize: 12 }}>{sha7(report.head)}</code>. Not from the description or comments.
        </p>
      </div>
    </section>
  );
}

function Walkthrough({ groups, lines }: { groups: ReturnType<typeof walkthrough>; lines: Map<string, FileLines> }) {
  if (!groups.length) return null;
  const nFiles = groups.reduce((n, g) => n + g.files.length, 0);
  return (
    <section aria-labelledby="h-walk">
      <div className="cx-h">
        <h2 id="h-walk">Walkthrough</h2>
        <span className="note">
          {plural(groups.length, "group")} · {plural(nFiles, "file")}
        </span>
      </div>
      <div className="box">
        <div className="cx-tblwrap">
          <table className="tbl cx-files">
            <thead>
              <tr>
                <th scope="col">Files</th>
                <th scope="col">What changed</th>
                <th scope="col" className="r">
                  Lines
                </th>
              </tr>
            </thead>
            <tbody>
              {groups.map((g) => {
                const add = g.files.reduce((n, f) => n + (lines.get(f.path)?.additions ?? 0), 0);
                const del = g.files.reduce((n, f) => n + (lines.get(f.path)?.deletions ?? 0), 0);
                const what = [
                  plural(g.facts, "fact"),
                  g.visible.length ? plural(g.visible.length, "change others can see", "changes others can see") : null,
                  g.findings.length ? plural(g.findings.length, "finding") : null,
                ].filter(Boolean);
                return (
                  <tr key={g.name}>
                    <td>
                      <span className="grp">{g.name}</span>
                      <span className="paths">{g.files.map((f) => f.path.slice(g.name === "(root)" ? 0 : g.name.length + 1)).join(", ")}</span>
                    </td>
                    <td className="line">{what.join(" · ")}</td>
                    <td className="r">
                      <span className="ch">
                        <span className="a">+{add}</span> <span className="d">−{del}</span>
                      </span>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>
    </section>
  );
}

const CHECK_CLASS: Record<string, string> = { ok: "passed", bad: "failed", run: "running", skip: "queued" };

function Checks({ owner, repo, runs, now }: { owner: string; repo: string; runs: RunDetail[] | { error: string }; now: number }) {
  return (
    <section id="checks" aria-labelledby="h-checks">
      <div className="cx-h">
        <h2 id="h-checks">Checks on the head</h2>
        {Array.isArray(runs) ? <span className="note tnum">{plural(runs.length, "run")}</span> : null}
      </div>
      <div className="box">
        {!Array.isArray(runs) ? (
          <div className="cx-pad" style={{ fontSize: 14, color: "var(--muted)" }}>
            Couldn&rsquo;t load the runs: {runs.error}
          </div>
        ) : runs.length ? (
          <div className="cx-tblwrap">
            <table className="tbl cx-checks">
              <thead>
                <tr>
                  <th scope="col">Check</th>
                  <th scope="col">Status</th>
                  <th scope="col" className="r">
                    Time
                  </th>
                </tr>
              </thead>
              <tbody>
                {runs.flatMap((r) => [
                  <CheckRow
                    key={`r${r.number}`}
                    href={runPath(owner, repo, r.number)}
                    name={`${r.workflow} #${r.number}`}
                    kind={`${r.trigger}${r.attempt > 1 ? ` · attempt ${r.attempt}` : ""} · ${plural(r.jobs.length, "job")}`}
                    status={r.status}
                    took={r.started_at ? elapsed(r.started_at, r.finished_at, now) : null}
                  />,
                  ...r.jobs.map((j: Job) => (
                    <CheckRow
                      key={`j${r.number}-${j.id}`}
                      href={runPath(owner, repo, r.number, j.key)}
                      name={`${r.workflow} / ${j.key}`}
                      kind={isReviewJob(j.steps) ? "review: findings above" : j.status === "cached" ? "restored from the step cache" : (j.ran_on ?? "job")}
                      status={j.status}
                      took={j.started_at ? elapsed(j.started_at, j.finished_at, now) : null}
                      job
                    />
                  )),
                ])}
              </tbody>
            </table>
          </div>
        ) : (
          <div className="cx-pad" style={{ fontSize: 14, color: "var(--muted)" }}>
            No CI run on this commit yet.
          </div>
        )}
      </div>
    </section>
  );
}

function CheckRow({ href, name, kind, status, took, job = false }: { href: string; name: string; kind: string; status: string; took: number | null; job?: boolean }) {
  const look = lookOf(status);
  return (
    <tr>
      <td style={job ? { paddingLeft: 36 } : undefined}>
        <Link href={href} className="nm">
          {name}
        </Link>
        <span className="kind">{kind}</span>
      </td>
      <td className="st">
        <span className={`cx-st ${CHECK_CLASS[look]}`}>
          <Icon id={iconOf(look)} />
          {statusWord(status)}
        </span>
      </td>
      <td className="dur r">{took != null ? duration(took) : "—"}</td>
    </tr>
  );
}

function Side({ report }: { report: Report }) {
  const e = effort(report);
  return (
    <aside className="cx-side" aria-label="Review details">
      <section className="box">
        <div className="box-b">
          <h3>Review effort</h3>
          <div className="cx-effort">
            <span className="pips" aria-hidden="true">
              {[1, 2, 3, 4, 5].map((i) => (
                <i key={i} className={i <= e.score ? "on" : ""} />
              ))}
            </span>
            <b>{e.score} of 5</b>
          </div>
          <p className="cx-reason">{e.reasons.join(", ")}.</p>
        </div>
      </section>
      <section className="box">
        <div className="box-b">
          <h3>Cost and time</h3>
          <p className="cx-reason" style={{ marginTop: 0 }}>
            Reviewed in {report.ms} ms: {plural(report.versions, "file version")} read, {report.from_cache} of them from the fact cache. Rules only, no AI.
          </p>
          <p className="cx-reason">
            Detectors: {report.detectors.join(", ")} · facts v{report.facts_version}
          </p>
        </div>
      </section>
    </aside>
  );
}
