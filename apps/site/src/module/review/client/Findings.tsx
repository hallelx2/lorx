"use client";
// The findings list from the review design (lorx/site/review.html): category filters, findings
// grouped by severity, and each finding opening onto its evidence, the before and after of a
// breaking change, and its fix. Only what the engine reported: a fix CI hasn't verified says so
// and is offered as a patch to copy, never applied (verified fixes: HAL-2102).
import { useMemo, useState } from "react";
import Link from "next/link";
import { blobPath } from "@/lib/paths";
import { Icon } from "@/module/app/components/Icon";
import { SevTag } from "../components/SevIcons";
import { bySeverity, CATEGORY_WORD, evidenceLines, factChange, fixPrompt, SEVERITIES, SEVERITY_WORD, users, type Category, type Finding, type Severity } from "../format";

type Props = {
  findings: Finding[];
  owner: string;
  repo: string;
  /** The commit the findings are about: links go to the code there. */
  head: string;
  /** The commit compared against, for the before side of a breaking change. */
  base?: string | null;
  /** Show the category by severity matrix above the list (the change request's Review tab);
   *  its cells filter the list. */
  matrix?: boolean;
};

export function Findings({ findings, owner, repo, head, base, matrix = false }: Props) {
  const [only, setOnly] = useState<Category | null>(null);
  const [sev, setSev] = useState<Severity | null>(null);
  const [open, setOpen] = useState<Set<string>>(() => new Set(findings.slice(0, 1).map((f) => f.id)));
  const categories = useMemo(() => {
    const m = new Map<Category, number>();
    for (const f of findings) m.set(f.category, (m.get(f.category) ?? 0) + 1);
    return [...m];
  }, [findings]);
  const shown = findings.filter((f) => (!only || f.category === only) && (!sev || f.severity === sev));
  const pick = (c: Category | null, s: Severity | null) => {
    const same = c === only && s === sev;
    setOnly(same ? null : c);
    setSev(same ? null : s);
  };
  const severities = SEVERITIES.filter((s) => findings.some((f) => f.severity === s));
  const toggle = (id: string) =>
    setOpen((s) => {
      const n = new Set(s);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });

  return (
    <>
      {matrix ? (
        <div className="cx-tblwrap">
          <table className="cx-matrix" aria-label="Findings by category and severity">
            <thead>
              <tr>
                <th scope="col" style={{ textAlign: "left", paddingLeft: 20 }}>
                  Category
                </th>
                {SEVERITIES.map((s) => (
                  <th scope="col" key={s}>
                    <SevTag severity={s} />
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {categories.map(([c]) => (
                <tr key={c}>
                  <th scope="row">{CATEGORY_WORD[c]}</th>
                  {SEVERITIES.map((s) => {
                    const n = findings.filter((f) => f.category === c && f.severity === s).length;
                    return n ? (
                      <td key={s}>
                        <button type="button" aria-pressed={only === c && sev === s} onClick={() => pick(c, s)} aria-label={`${n} ${SEVERITY_WORD[s].toLowerCase()} ${CATEGORY_WORD[c].toLowerCase()} finding${n > 1 ? "s" : ""}`}>
                          {n}
                        </button>
                      </td>
                    ) : (
                      <td key={s} className="z">
                        0
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : null}
      {matrix && severities.length > 1 ? (
        <div className="rf-filters">
          <div className="seg2" role="group" aria-label="Filter by severity">
            <button type="button" aria-pressed={sev === null} onClick={() => setSev(null)}>
              All severities
            </button>
            {severities.map((s) => (
              <button type="button" key={s} aria-pressed={sev === s} onClick={() => setSev(sev === s ? null : s)}>
                {SEVERITY_WORD[s]}
              </button>
            ))}
          </div>
          <span className="r tnum" style={{ marginLeft: "auto", fontSize: 13, color: "var(--muted)" }}>
            {shown.length} of {findings.length}
          </span>
        </div>
      ) : null}
      {categories.length > 1 ? (
        <div className="rf-filters">
          <div className="seg2" role="group" aria-label="Filter by category">
            <button type="button" aria-pressed={only === null} onClick={() => setOnly(null)}>
              All <span className="tnum">{findings.length}</span>
            </button>
            {categories.map(([c, n]) => (
              <button type="button" key={c} aria-pressed={only === c} onClick={() => setOnly(only === c ? null : c)}>
                {CATEGORY_WORD[c]} <span className="tnum">{n}</span>
              </button>
            ))}
          </div>
        </div>
      ) : null}
      {shown.length === 0 ? (
        <div className="empty" style={{ padding: 24 }}>
          No findings match these filters.
        </div>
      ) : null}
      {bySeverity(shown).map(([level, list]) => (
        <div className="rf-group" key={level}>
          <h3>
            <SevTag severity={level} />
            <span className="tnum">{list.length}</span>
          </h3>
          {list.map((f) => (
            <Item key={f.id} f={f} open={open.has(f.id)} onToggle={() => toggle(f.id)} owner={owner} repo={repo} head={head} base={base} />
          ))}
        </div>
      ))}
    </>
  );
}

function Item({ f, open, onToggle, owner, repo, head, base }: { f: Finding; open: boolean; onToggle: () => void } & Omit<Props, "findings">) {
  const detail = `fd-${f.id}`;
  return (
    <div className="rf-item" data-cat={f.category}>
      <button type="button" className="rf-row" aria-expanded={open} aria-controls={detail} onClick={onToggle}>
        <svg className="cv" aria-hidden="true">
          <use href="#d-chev-r" />
        </svg>
        <SevTag severity={f.severity} />
        <span className="rf-body">
          <span className="rf-msg">{f.message}</span>
          <span className="meta">
            <code translate="no">{f.rule}</code>
            <span className="lb">{CATEGORY_WORD[f.category]}</span>
          </span>
        </span>
        <span className="loc" translate="no">
          {f.at.path}
          {f.at.line ? `:${f.at.line}` : ""}
        </span>
      </button>
      <div className="rf-detail" id={detail} hidden={!open}>
        <Evidence f={f} owner={owner} repo={repo} head={head} base={base} />
        <Fix f={f} />
        <div className="rf-acts" style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          {f.fix ? <CopyPatch diff={f.fix.diff} /> : null}
          <CopyPrompt f={f} owner={owner} repo={repo} head={head} />
        </div>
      </div>
    </div>
  );
}

function Evidence({ f, owner, repo, head, base }: { f: Finding } & Omit<Props, "findings">) {
  const change = factChange(f);
  const lines = evidenceLines(f);
  const used = users(f);
  const file = f.at.path.split("/").pop();
  const open = (
    <Link href={`${blobPath(owner, repo, head, f.at.path)}${f.at.line ? `#L${f.at.line}` : ""}`}>Open {file}</Link>
  );
  return (
    <>
      {change && (change.before || change.after) ? (
        <div>
          <div className="rf-h4">
            {change.kind.replace(/_/g, " ")} · <code style={{ fontWeight: 500, fontSize: "12px" }}>{change.key}</code>
            <span className="r">{open}</span>
          </div>
          <div className="rf-bc" role="group" aria-label="Before and after">
            <div className="before">
              <div className="bh">
                Before{base ? <code>{base.slice(0, 7)}</code> : null}
              </div>
              <pre translate="no">{change.before ?? "(not there)"}</pre>
            </div>
            <div className="after">
              <div className="bh">
                After<code>{head.slice(0, 7)}</code>
              </div>
              <pre translate="no">{change.after ?? "(removed)"}</pre>
            </div>
          </div>
        </div>
      ) : null}
      {lines.length ? (
        <div>
          <div className="rf-h4">
            Evidence
            <span className="r">
              {f.evidence.some((e) => e.type === "flow") ? "source to sink · " : "matched code · "}
              {open}
            </span>
          </div>
          <div className="rf-ev">
            <div className="code">
              <table>
                <tbody>
                  {lines.map((l, i) => (
                    <tr key={i} className={l.at === String(f.at.line) || l.tag ? "hl" : ""}>
                      <td className="ln">{l.at}</td>
                      <td translate="no">{l.text}</td>
                      <td className="rf-tag">{l.tag ? <span className="lb">{l.tag}</span> : null}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      ) : null}
      {used.length ? (
        <div>
          <div className="rf-h4">
            Code that uses it<span className="r">{used.length} places</span>
          </div>
          <div className="rf-uses">
            {used.map((u, i) => (
              <Link key={i} href={`${blobPath(owner, repo, head, u.path)}${u.line ? `#L${u.line}` : ""}`}>
                <Icon id="d-file" />
                <code>
                  {u.path}
                  {u.line ? `:${u.line}` : ""}
                </code>
                <span />
              </Link>
            ))}
          </div>
        </div>
      ) : null}
    </>
  );
}

function Fix({ f }: { f: Finding }) {
  if (!f.fix) return <p className="rf-nofix">No automatic fix for this one.</p>;
  const verified = f.fix.verified === true;
  const rows = f.fix.diff.split("\n").filter((l) => l.length > 0);
  return (
    <div className="rf-fix">
      <div className="rf-h4">
        Fix
        <span className="r">
          {verified ? (
            <span className="rf-ver">
              <Icon id="d-ok" />
              Verified
            </span>
          ) : (
            <span className="rf-unver">Not verified by CI yet</span>
          )}
        </span>
      </div>
      <div className="diff">
        <table className="diff-b" style={{ width: "100%" }}>
          <tbody>
            {rows.map((l, i) => {
              const kind = l.startsWith("@@") ? "hunk" : l.startsWith("+") && !l.startsWith("+++") ? "add" : l.startsWith("-") && !l.startsWith("---") ? "del" : l.startsWith("+++") || l.startsWith("---") ? "file" : "ctx";
              return (
                <tr key={i} className={kind}>
                  <td className="t" translate="no">
                    {l}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
}

function CopyPatch({ diff }: { diff: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(diff);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  };
  return (
    <>
      <button type="button" className="btn btn-ghost btn-xs" onClick={copy}>
        <Icon id="d-copy" />
        {copied ? "Copied" : "Copy patch"}
      </button>
      <span className="sr-only" aria-live="polite">
        {copied ? "Patch copied." : ""}
      </span>
    </>
  );
}

/** The finding as a prompt for a coding agent: what, where, the evidence and any suggested fix. */
function CopyPrompt({ f, owner, repo, head }: { f: Finding; owner: string; repo: string; head: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(fixPrompt(f, `${owner}/${repo}`, head));
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  };
  return (
    <>
      <button type="button" className="btn btn-ghost btn-xs" onClick={copy}>
        <Icon id="d-bot" />
        {copied ? "Prompt copied" : "Copy prompt for an agent"}
      </button>
      <span className="sr-only" aria-live="polite">
        {copied ? "Prompt copied." : ""}
      </span>
    </>
  );
}
