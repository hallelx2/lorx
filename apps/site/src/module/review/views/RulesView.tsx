// /{owner}/{repo}/review/rules: the rules this repository's reviews run (rules.html's Rules tab),
// from the engine's own catalog: each built-in detector says which rules it reports, in what
// category, at most how severe, and what it looks for. Repository rules in .lorx/rules,
// sentence-to-rule, contract packs and per-rule hit history join this page as the engine gains
// them (HAL-2096, HAL-2097, HAL-2098, HAL-2099); until then it lists only what really runs.
import { CodePage } from "@/module/code/components/CodePage";
import type { Repo } from "@/module/code/data.server";
import { Icon } from "@/module/app/components/Icon";
import { SevIcons, SevTag } from "../components/SevIcons";
import { CATEGORY_WORD, SEVERITIES, type Category, type RuleInfo } from "../format";
import css from "../styles";

type Props = { repo: Repo; rules: RuleInfo[] | { error: string } };

export function RulesView({ repo, rules }: Props) {
  return (
    <CodePage repo={repo} tab="actions" extraCss={css}>
      <SevIcons />
      <div className="ru-head">
        <div>
          <h1>Rules</h1>
          <p>
            What the review checks on every push and change request, with <code>bit review</code> on your machine and in CI.
          </p>
        </div>
      </div>
      <div className="ru-panel" style={{ marginTop: 22 }}>
        {Array.isArray(rules) ? <Catalog rules={rules} /> : <Failed error={rules.error} />}
      </div>
    </CodePage>
  );
}

function Catalog({ rules }: { rules: RuleInfo[] }) {
  // Grouped by category, most severe first within each, as the engine orders its findings.
  const rank = (r: RuleInfo) => SEVERITIES.indexOf(r.severity);
  const categories = [...new Set(rules.map((r) => r.category))] as Category[];
  const sorted = categories.flatMap((c) =>
    rules.filter((r) => r.category === c).sort((a, b) => rank(a) - rank(b) || a.id.localeCompare(b.id)),
  );
  return (
    <>
      <div className="ru-h">
        <h2>Built-in rules</h2>
        <span className="note tnum">
          {rules.length} rules in {categories.length} categories · all on
        </span>
      </div>
      <div className="box">
        <div style={{ overflowX: "auto" }}>
          <table className="tbl ru-tbl">
            <thead>
              <tr>
                <th scope="col">Rule</th>
                <th scope="col">Category</th>
                <th scope="col">Severity, at most</th>
              </tr>
            </thead>
            <tbody>
              {sorted.map((r) => (
                <tr key={r.id} id={r.id}>
                  <td className="c-name">
                    <span className="id" translate="no">
                      {r.id}
                    </span>
                    <span className="desc">{r.summary}</span>
                    {/* On a phone the category and severity columns fold into this line. */}
                    <span className="hide-d" style={{ marginTop: 8 }}>
                      <span className="lb ru-kind" style={{ marginRight: 8 }}>
                        {CATEGORY_WORD[r.category]}
                      </span>
                      <SevTag severity={r.severity} />
                    </span>
                  </td>
                  <td className="c-kind">
                    <span className="lb ru-kind">{CATEGORY_WORD[r.category]}</span>
                  </td>
                  <td className="c-sev">
                    <SevTag severity={r.severity} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <p className="ru-foot">
          A finding can be milder than its rule&rsquo;s most severe: less certain evidence, internal code or tests. Every finding names its rule, so you can find it here.
        </p>
        <p className="ru-foot">
          Measured on every push to Lorx: the seeded corpus in <code>crates/lorx-review/tests/corpus</code> fails CI on any missed case or false alarm, so
          precision and recall on it are 1.00 for data leaks, security and efficiency. Breaking changes are checked on real commits.
        </p>
      </div>
    </>
  );
}

function Failed({ error }: { error: string }) {
  return (
    <div className="box">
      <div className="rf-quiet">
        <Icon id="d-fail" />
        <div>
          <b>Couldn&rsquo;t load the rules</b>
          <p>{error}</p>
        </div>
      </div>
    </div>
  );
}
