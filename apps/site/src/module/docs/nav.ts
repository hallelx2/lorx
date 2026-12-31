// The docs' sections and pages, in reading order (HAL-1715). A page's Markdown is
// content/docs/<section>/<page>.md; its title and description come from that file.
export type Section = { id: string; title: string; icon: string; blurb: string; pages: string[] };

export const SECTIONS: Section[] = [
  { id: "get-started", title: "Get started", icon: "i-repo", blurb: "Install bit, make a repository, move from GitHub", pages: ["install", "first-repository", "connect", "move-from-github"] },
  { id: "ci", title: "CI", icon: "i-actions", blurb: "Workflows, local runs, runners", pages: ["workflows", "run-locally", "runs-on-lorx", "runners"] },
  { id: "change-requests", title: "Change requests", icon: "i-cr", blurb: "Open, review, merge, protect branches", pages: ["open-and-review", "merge", "branch-rules"] },
  { id: "bit", title: "bit", icon: "i-terminal", blurb: "The command line, every command", pages: ["overview", "reference"] },
  { id: "account", title: "Account & security", icon: "i-shield", blurb: "Tokens, keys, your log", pages: ["tokens", "ssh-keys", "security"] },
  { id: "api", title: "API", icon: "i-code", blurb: "Authenticate, errors, the OpenAPI document", pages: ["overview"] },
  { id: "agents", title: "Agents", icon: "i-sandbox", blurb: "A skill, plain-text docs, JSON output", pages: ["overview"] },
  { id: "more", title: "More", icon: "i-code", blurb: "Self-host the same binary", pages: ["self-hosting"] },
];

/** Every page as [section, page], in reading order. */
export const ALL: [string, string][] = SECTIONS.flatMap((s) => s.pages.map((p) => [s.id, p] as [string, string]));

export const docPath = (section: string, page: string, base = "/docs") => (base ? `${base}/${section}/${page}` : `/${section}/${page}`);
export const docsHomePath = (base = "/docs") => base || "/";

/** Short sidebar labels, matching the approved docs design. Page titles stay on the article. */
export const NAV_LABEL: Record<string, string> = {
  "get-started/install": "Install bit",
  "get-started/first-repository": "Create a repository and push",
  "get-started/connect": "Connect over HTTPS or SSH",
  "get-started/move-from-github": "Move from GitHub",
  "ci/workflows": "Workflow files",
  "ci/run-locally": "Run CI on your machine",
  "ci/runs-on-lorx": "CI runs on Lorx",
  "ci/runners": "Runners",
  "bit/overview": "What bit is",
  "bit/reference": "Command reference",
  "change-requests/open-and-review": "Open and review",
  "change-requests/branch-rules": "Branch rules",
  "change-requests/merge": "Merge and auto-merge",
  "account/ssh-keys": "SSH and signing keys",
  "account/tokens": "Access tokens",
  "account/security": "Security",
  "agents/overview": "Lorx for agents",
  "api/overview": "API",
  "more/self-hosting": "Self-hosting",
};
