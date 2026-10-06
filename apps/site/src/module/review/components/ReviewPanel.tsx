// The review job's panel on the run page (review.html's findings panel): in place of the log, the
// findings the job reported, from the server's review of the same two commits (the run's base
// and its commit), which is the report `bit review --ci` printed in the job.
import Link from "next/link";
import { reviewRulesPath, runPath } from "@/lib/paths";
import { Icon } from "@/module/app/components/Icon";
import { Findings } from "../client/Findings";
import { plural, severityLine, sha7, type Report } from "../format";
import type { ReviewResult } from "../data.server";

type Props = {
  owner: string;
  repo: string;
  run: number;
  /** The job's key, for the link to its raw log. */
  job: string;
  /** The job's status, for the header's mark. */
  status: string;
  /** The run's base: null when there was nothing to compare against. */
  base: string | null | undefined;
  result: ReviewResult | null;
};

export function ReviewPanel({ owner, repo, run, job, status, base, result }: Props) {
  const rawLog = (
    <Link className="btn btn-ghost btn-xs" href={`${runPath(owner, repo, run, job)}&log=1`} scroll={false}>
      <Icon id="d-list" />
      Raw log
    </Link>
  );
  const failed = ["failed", "cancelled"].includes(status);
  const mark = failed ? { id: "d-fail", color: "var(--bad)" } : { id: "d-okc", color: "var(--accent-text)" };

  if (!base) {
    return (
      <section className="box" aria-labelledby="rv-h">
        <div className="box-h">
          <svg aria-hidden="true" style={{ width: 16, height: 16, color: "var(--muted)" }}>
            <use href="#d-skip" />
          </svg>
          <span id="rv-h">{job}</span>
          <span className="r" style={{ display: "flex", gap: 6, marginLeft: "auto" }}>
            {rawLog}
          </span>
        </div>
        <div className="rf-quiet">
          <Icon id="sev-info" />
          <div>
            <b>Nothing to review</b>
            <p>
              No base commit to compare against (a run started by hand, or a default branch&rsquo;s first push), so there is nothing to review. Runs from a push or a
              change request have a base, and review runs on those.
            </p>
          </div>
        </div>
      </section>
    );
  }

  if (!result || result.error !== undefined) {
    return (
      <section className="box" aria-labelledby="rv-h">
        <div className="box-h">
          <svg aria-hidden="true" style={{ width: 16, height: 16, color: mark.color }}>
            <use href={`#${mark.id}`} />
          </svg>
          <span id="rv-h">{job}</span>
          <span className="r" style={{ display: "flex", gap: 6, marginLeft: "auto" }}>
            {rawLog}
          </span>
        </div>
        <div className="rf-quiet">
          <Icon id="d-fail" />
          <div>
            <b>Couldn&rsquo;t load the findings</b>
            <p>{result?.error ?? "The review didn't answer."} The job&rsquo;s own output is in its raw log.</p>
          </div>
        </div>
      </section>
    );
  }

  const report = result.report;
  return (
    <section className="box rf-panel" aria-labelledby="rv-h">
      <div className="box-h">
        <svg aria-hidden="true" style={{ width: 16, height: 16, color: mark.color }}>
          <use href={`#${mark.id}`} />
        </svg>
        <span id="rv-h">{job}</span>
        <span className="r" style={{ display: "flex", gap: 6, marginLeft: "auto" }}>
          {rawLog}
        </span>
      </div>
      {report.findings.length ? (
        <>
          <Summary report={report} owner={owner} repo={repo} />
          <Findings findings={report.findings} owner={owner} repo={repo} head={report.head} base={report.base} />
        </>
      ) : (
        <div className="rf-quiet">
          <Icon id="d-ok" />
          <div>
            <b className="tnum">
              No findings · {plural(report.files, "file")} reviewed in {report.ms} ms
            </b>
            <p>
              Compared <code>{sha7(report.head)}</code> against <code>{sha7(report.base)}</code> with the{" "}
              <Link href={reviewRulesPath(owner, repo)} className="ul">
                built-in rules
              </Link>
              .
            </p>
          </div>
        </div>
      )}
    </section>
  );
}

/** "3 findings · 1 high · 2 medium · reviewed 14 files in 35 ms against a1b2c3d". */
export function Summary({ report, owner, repo }: { report: Report; owner: string; repo: string }) {
  return (
    <div className="rf-sum" role="status">
      <b>{plural(report.findings.length, "finding")}</b>
      {severityLine(report.findings).map((s) => (
        <span key={s} style={{ display: "contents" }}>
          <span className="dotsep">·</span>
          <span>{s}</span>
        </span>
      ))}
      <span className="dotsep">·</span>
      <span>
        reviewed {plural(report.files, "file")} in {report.ms} ms{report.base ? " against " : ""}
        {report.base ? <code>{sha7(report.base)}</code> : null}
      </span>
      <span className="r">
        <Link href={reviewRulesPath(owner, repo)} style={{ textDecoration: "underline", textUnderlineOffset: 3 }}>
          Rules
        </Link>
      </span>
    </div>
  );
}
