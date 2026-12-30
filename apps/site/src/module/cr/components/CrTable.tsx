// Change requests as a ledger: the request, where it stands, its last run. Review findings and
// approvals are not columns: the list endpoint does not return them, and a made-up blank would
// read as "none".
import Link from "next/link";
import { crPath, runPath } from "@/lib/paths";
import type { Run } from "@/module/actions/format";
import { statusWord } from "@/module/actions/format";
import { Ico } from "@/module/app/components/Ico";
import { runKind, St, Strip } from "@/module/app/components/State";
import { ago, exact, short } from "../format";
import type { CrSummary } from "../types";

export type CrRow = { cr: CrSummary; owner: string; repo: string; run?: Run | null };

const STATE: Record<string, [pill: string, word: string]> = {
  open: ["pill run", "Open"],
  draft: ["pill out", "Draft"],
  merged: ["pill cached", "Merged"],
  closed: ["pill", "Closed"],
};

/** The newest run made for a change request, among the repository's latest runs. */
export function runOf(cr: CrSummary, runs: Run[]): Run | null {
  return runs.find((r) => r.source.change_request === cr.number) ?? runs.find((r) => r.branch === cr.head.ref && r.commit === cr.head.sha) ?? null;
}

export function CrTable({ rows, showRepo = false }: { rows: CrRow[]; showRepo?: boolean }) {
  return (
    <div className="ledger-w">
      <table className="ledger" data-list="">
        <thead>
          <tr>
            <th style={{ width: 36 }}>
              <span className="sr-only">Kind</span>
            </th>
            <th>Change request</th>
            <th>State</th>
            <th className="hide-m">CI</th>
            <th className="hide-m" style={{ textAlign: "right" }}>
              Updated
            </th>
          </tr>
        </thead>
        <tbody>
          {rows.map(({ cr, owner, repo, run }) => {
            const [pill, word] = STATE[cr.state] ?? ["pill", cr.state];
            const when = cr.state === "merged" ? cr.merged_at : cr.state === "closed" ? cr.closed_at : cr.created_at;
            const verb = cr.state === "merged" ? "merged" : cr.state === "closed" ? "closed" : "opened";
            return (
              <tr key={`${owner}/${repo}#${cr.number}`} data-cr={cr.number}>
                <td>
                  <Ico n={cr.state === "merged" ? "merge" : "cr"} />
                </td>
                <td className="t">
                  <Link href={crPath(owner, repo, cr.number)}>{cr.title}</Link>
                  <div className="m" title={when ? exact(when) : undefined}>
                    {[showRepo ? repo : null, `#${cr.number}`, cr.author, cr.head.ref, `${verb} ${ago(when)}`].filter(Boolean).join(" · ")}
                    {cr.head.deleted ? " · branch deleted" : ""}
                  </div>
                </td>
                <td>
                  <span className={pill}>{word}</span>
                </td>
                <td className="hide-m">
                  {run ? (
                    <Link className="ci" href={runPath(owner, repo, run.number)} aria-label={`${run.workflow} #${run.number}: ${statusWord(run.status)}`}>
                      <St kind={runKind(run)} label={statusWord(run.status)} /> <Strip run={run} />
                    </Link>
                  ) : (
                    <span className="mono faint">no run</span>
                  )}
                </td>
                <td className="num faint hide-m" title={exact(cr.updated_at)}>
                  {short(cr.updated_at)}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
