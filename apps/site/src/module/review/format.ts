// Lorx Review's report, as the API serialises it from the engine's own types (lorx-review's
// `Report`, via its `schema` feature): the same report `bit review --json` prints. Helpers here
// only arrange what the engine said; they never add findings or numbers of their own.
import type { components } from "@lorx/api";

type S = components["schemas"];
export type Report = S["Report"];
export type Finding = Report["findings"][number];
export type Evidence = Finding["evidence"][number];
export type Severity = S["Severity"];
export type Category = S["Category"];
export type FileDiff = Report["diff"]["files"][number];
export type RuleInfo = S["RuleInfo"];

/** Most severe first: the order findings arrive in, and the order groups show. */
export const SEVERITIES: Severity[] = ["critical", "high", "medium", "low", "info"];

export const SEVERITY_WORD: Record<Severity, string> = {
  critical: "Critical",
  high: "High",
  medium: "Medium",
  low: "Low",
  info: "Info",
};

export const CATEGORY_WORD: Record<Category, string> = {
  breaking: "Breaking change",
  data_leak: "Data leak",
  security: "Security",
  efficiency: "Efficiency",
  convention: "Convention",
  correctness: "Correctness",
  testing: "Testing",
};

export const sha7 = (s: string | null | undefined) => (s ? s.slice(0, 7) : "");

export function plural(n: number, one: string, many = `${one}s`) {
  return `${n} ${n === 1 ? one : many}`;
}

/** Findings by severity, most severe first, only the severities present. */
export function bySeverity(findings: Finding[]): [Severity, Finding[]][] {
  return SEVERITIES.map((s) => [s, findings.filter((f) => f.severity === s)] as [Severity, Finding[]]).filter(([, l]) => l.length > 0);
}

/** How many findings per category and severity: the matrix on the change request. */
export function counts(findings: Finding[]) {
  const by = new Map<Category, Map<Severity, number>>();
  for (const f of findings) {
    const row = by.get(f.category) ?? new Map<Severity, number>();
    row.set(f.severity, (row.get(f.severity) ?? 0) + 1);
    by.set(f.category, row);
  }
  return by;
}

/** Per category: how many findings, and the most severe one's severity. Most severe first. */
export function countByCategory(findings: Finding[]): [Category, number, Severity][] {
  return [...counts(findings)]
    .map(([c, row]) => [c, [...row.values()].reduce((a, b) => a + b, 0), SEVERITIES.find((s) => row.has(s))!] as [Category, number, Severity])
    .sort((a, b) => SEVERITIES.indexOf(a[2]) - SEVERITIES.indexOf(b[2]));
}

/** "1 high · 2 medium": the severities present, most severe first. */
export function severityLine(findings: Finding[]): string[] {
  return bySeverity(findings).map(([s, l]) => `${l.length} ${SEVERITY_WORD[s].toLowerCase()}`);
}

/** Fact kinds other code, clients or the database can see: what "What others can see" lists. */
export const VISIBLE_KINDS = ["public_api", "route", "api_field", "table", "column", "migration"] as const;
export const KIND_WORD: Record<string, string> = {
  public_api: "Public API",
  route: "Route",
  api_field: "API field",
  table: "Table",
  column: "Column",
  migration: "Migration",
};

export type VisibleChange = { file: string; kind: string; key: string; change: "added" | "removed" | "changed"; before?: string; after?: string; line?: number | null };

/** Every change to something other code can see, from the fact diff, file by file. */
export function visibleChanges(report: Report): VisibleChange[] {
  const out: VisibleChange[] = [];
  const visible = (k: string) => (VISIBLE_KINDS as readonly string[]).includes(k);
  for (const f of report.diff.files) {
    for (const a of f.added) if (visible(a.kind)) out.push({ file: f.path, kind: a.kind, key: a.key, change: "added", after: a.value, line: a.line });
    for (const r of f.removed) if (visible(r.kind)) out.push({ file: f.path, kind: r.kind, key: r.key, change: "removed", before: r.value, line: r.line });
    for (const c of f.changed)
      if (visible(c.kind)) out.push({ file: f.path, kind: c.kind, key: c.key, change: "changed", before: c.before, after: c.after, line: c.line_after });
  }
  return out;
}

/** The package a path belongs to, for grouping: its crate or app folder (`crates/x`, `apps/x`,
 *  `packages/x`), else its top folder, else the repository root. */
export function groupOf(path: string): string {
  const parts = path.split("/");
  if (parts.length >= 2 && ["crates", "apps", "packages", "services", "libs"].includes(parts[0])) return `${parts[0]}/${parts[1]}`;
  return parts.length > 1 ? parts[0] : "(root)";
}

export type Group = { name: string; files: FileDiff[]; facts: number; visible: VisibleChange[]; findings: Finding[] };

/** The walkthrough: changed files grouped by package, each with its fact changes, the changes
 *  others can see and the findings in it. */
export function walkthrough(report: Report): Group[] {
  const visible = visibleChanges(report);
  const groups = new Map<string, Group>();
  for (const f of report.diff.files) {
    const name = groupOf(f.path);
    const g = groups.get(name) ?? { name, files: [], facts: 0, visible: [], findings: [] };
    g.files.push(f);
    g.facts += f.added.length + f.removed.length + f.changed.length;
    groups.set(name, g);
  }
  for (const v of visible) groups.get(groupOf(v.file))?.visible.push(v);
  for (const x of report.findings) groups.get(groupOf(x.at.path))?.findings.push(x);
  return [...groups.values()].sort((a, b) => b.visible.length - a.visible.length || b.facts - a.facts || a.name.localeCompare(b.name));
}

/** Review effort, 1 to 5, from what the change does, with the reasons it rests on. A fixed
 *  rule, so the same change always scores the same: packages touched, changes others can see
 *  (migrations count double), and the findings at medium or above. */
export function effort(report: Report): { score: number; reasons: string[] } {
  const groups = walkthrough(report);
  const visible = visibleChanges(report);
  const migrations = visible.filter((v) => v.kind === "migration").length;
  const serious = report.findings.filter((f) => ["critical", "high", "medium"].includes(f.severity)).length;
  const points = Math.max(0, groups.length - 1) + visible.length - migrations + migrations * 2 + serious * 2 + Math.floor(report.files / 10);
  const score = points === 0 ? 1 : points <= 3 ? 2 : points <= 8 ? 3 : points <= 16 ? 4 : 5;
  const reasons = [plural(groups.length, "package"), plural(visible.length - migrations, "change others can see", "changes others can see")];
  if (migrations) reasons.push(plural(migrations, "migration"));
  if (serious) reasons.push(`${plural(serious, "finding")} at medium or above`);
  reasons.push(plural(report.files, "file"));
  return { score, reasons };
}

/** A finding's evidence as code lines: the first `code` excerpt, or the flow's steps. */
export function evidenceLines(f: Finding): { at: string; text: string; tag?: string }[] {
  const out: { at: string; text: string; tag?: string }[] = [];
  for (const e of f.evidence) {
    if (e.type === "code") out.push({ at: `${e.at.line ?? ""}`, text: e.text });
    if (e.type === "flow") {
      const last = e.steps.length - 1;
      e.steps.forEach((s, i) =>
        out.push({ at: `${s.line || ""}`, text: s.path, tag: last === 0 ? "source and sink" : i === 0 ? "source" : i === last ? "sink" : undefined }),
      );
    }
  }
  return out;
}

/** The before and after of a fact change, for a breaking change. */
export function factChange(f: Finding): { kind: string; key: string; before?: string | null; after?: string | null } | null {
  for (const e of f.evidence) if (e.type === "fact_change") return { kind: e.kind, key: e.key, before: e.before, after: e.after };
  return null;
}

/** Places that use what changed, when the finding names them. */
export function users(f: Finding) {
  for (const e of f.evidence) if (e.type === "users") return e.at;
  return [];
}

/** Whether a CI job is a review: one of its steps runs `bit review` (directly, or through
 *  `cargo run -p bit -- review` as Lorx's own CI does). */
export function isReviewJob(steps: { run: string }[]): boolean {
  return steps.some((s) => /\bbit\b[^\n]*?\breview\b/.test(s.run));
}

/** A finding as a prompt for a coding agent: the repository and commit, what was found and
 *  where, its evidence, and the suggested fix with whether CI has verified it. Only the
 *  finding's own content, so the agent works from what the engine saw. */
export function fixPrompt(f: Finding, repo: string, head: string): string {
  const where = `${f.at.path}${f.at.line ? `:${f.at.line}` : ""}`;
  const out = [
    `Fix one review finding in ${repo} at ${sha7(head)}.`,
    "",
    `${SEVERITY_WORD[f.severity]} · ${CATEGORY_WORD[f.category]} · ${f.rule}`,
    `${where}: ${f.message}`,
  ];
  const change = factChange(f);
  if (change) out.push("", `What changed (${change.kind}, ${change.key}):`, `  before: ${change.before ?? "(not there)"}`, `  after:  ${change.after ?? "(removed)"}`);
  const lines = evidenceLines(f);
  if (lines.length) out.push("", "Evidence:", ...lines.map((l) => `  ${l.at ? `${l.at}: ` : ""}${l.text}${l.tag ? `  (${l.tag})` : ""}`));
  const used = users(f);
  if (used.length) out.push("", "Code that uses it:", ...used.map((u) => `  ${u.path}${u.line ? `:${u.line}` : ""}`));
  if (f.fix) out.push("", f.fix.verified ? "A fix CI has verified:" : "A suggested fix, not verified by CI:", f.fix.diff.trimEnd());
  out.push("", "Keep the change to this finding, and run the tests that cover it.");
  return out.join("\n");
}
