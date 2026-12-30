// /{owner}/{repo}/review/rules: the rules this repository's reviews run, from the engine's own
// catalogue: each built-in detector says which rules it reports, in what category, at most how
// severe, and what it looks for. Turning a rule off or changing its level per repository is not
// something the engine does yet, so there is nothing to switch here (HAL-2096 to HAL-2099).
import Link from "next/link";
import { CodePage } from "@/module/code/components/CodePage";
import type { Repo } from "@/module/code/data.server";
import { Ico } from "@/module/app/components/Ico";
import { repoRulesPath } from "@/lib/paths";
import { CATEGORY_WORD, SEVERITIES, SEVERITY_WORD, type Category, type RuleInfo } from "../format";

type Props = { repo: Repo; rules: RuleInfo[] | { error: string } };

const RED: ReadonlySet<string> = new Set(["critical", "high"]);

export function RulesView({ repo, rules }: Props) {
  return (
    <CodePage repo={repo} tab="review">
      <div className="cols w400">
        {Array.isArray(rules) ? (
          <Catalog rules={rules} />
        ) : (
          <div className="note bad" role="alert">
            <Ico n="warn" />
            <div>Couldn’t load the rules: {rules.error}</div>
          </div>
        )}
        <div className="stack">
          <div className="panel" style={{ padding: "16px" }}>
            <p className="eyebrow" style={{ marginBottom: "10px" }}>
              Run it yourself
            </p>
            <div className="code">
              <span className="ell">bit review</span>
              <button type="button" className="cp" data-copy="bit review" data-copy-msg="Command copied.">
                Copy
              </button>
            </div>
            <p className="faint-note">The same rules, on your machine, before you push.</p>
          </div>
          <div className="dash-note">
            <Ico n="shield" />
            <div>
              Every rule runs on every push and change request. To stop a merge on findings of a given severity, set it on a{" "}
              {repo.viewer.can.includes("admin") ? (
                <Link className="lnk" href={repoRulesPath(repo.owner.username, repo.name)}>
                  branch rule
                </Link>
              ) : (
                "branch rule"
              )}
              . A finding can be milder than its rule’s most severe: less certain evidence, internal code or tests.
            </div>
          </div>
        </div>
      </div>
    </CodePage>
  );
}

function Catalog({ rules }: { rules: RuleInfo[] }) {
  // Grouped by category, most severe first within each, as the engine orders its findings.
  const rank = (r: RuleInfo) => SEVERITIES.indexOf(r.severity);
  const categories = [...new Set(rules.map((r) => r.category))] as Category[];
  const sorted = categories.flatMap((c) => rules.filter((r) => r.category === c).sort((a, b) => rank(a) - rank(b) || a.id.localeCompare(b.id)));
  return (
    <div className="panel">
      <div className="panel-h">
        <h2>Rules</h2>
        <span className="mono tip">
          {rules.length} rules in {categories.length} categories, all on
        </span>
      </div>
      <table className="ledger rules-t">
        <tbody>
          {sorted.map((r) => (
            <tr key={r.id} id={r.id}>
              <td>
                <span className={RED.has(r.severity) ? "pill fail" : "pill"}>{CATEGORY_WORD[r.category]}</span>
              </td>
              <td className="t">
                <code translate="no">{r.id}</code>
                <div className="m">{r.summary}</div>
              </td>
              <td className="num" title="The most severe a finding of this rule can be">
                {SEVERITY_WORD[r.severity].toLowerCase()}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
