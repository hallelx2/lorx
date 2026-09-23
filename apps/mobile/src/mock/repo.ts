// TEMPORARY: repositories and branches, copied from design-source/mobile/repo.html.
// Replaced by the lorx-server API (HAL-1455); delete this file with the swap.
export type RepoInfo = { d: string; site: string; st: number; fk: number; w: number; commit: string; langs: [string, number][] };

export const REPOS: Record<string, RepoInfo> = {
  "lorx/lorx": { d: "The forge: git hosting, change requests, actions and a review engine. One binary.", site: "lorx.dev", st: 1240, fk: 86, w: 64, commit: "a41c9e2", langs: [["Rust", 78], ["TypeScript", 14], ["Nix", 5], ["Other", 3]] },
  "lorx/bit": { d: "The bit command line. Stacks, signed pushes and a clone that fetches on demand.", site: "lorx.dev/bit", st: 612, fk: 31, w: 40, commit: "0f3e1aa", langs: [["Rust", 94], ["Shell", 6]] },
  "lorx/runner-images": { d: "Warm pool images for Linux and macOS runners, built with Nix.", site: "lorx.dev/runners", st: 95, fk: 12, w: 18, commit: "c77d0b4", langs: [["Nix", 71], ["Shell", 29]] },
  "hallelx2/dotfiles": { d: "Shell, editor and bit config.", site: "github.com/hallelx2", st: 24, fk: 3, w: 2, commit: "19be6f0", langs: [["Shell", 62], ["Lua", 38]] },
};
export const UNKNOWN_REPO: RepoInfo = { d: "No description yet.", site: "", st: 0, fk: 0, w: 1, commit: "0000000", langs: [["Rust", 100]] };

/** [name, note, ci state, ci line] */
export const BRANCHES: [string, string, "ok" | "run" | "bad", string][] = [
  ["main", "default", "ok", "ci #317 passed · 2 hours ago"],
  ["feat/dag", "#42 · tomi", "run", "ci #319 running · 4 of 6 jobs"],
  ["fix/lx-127", "agent session 7f3b", "ok", "ci #320 passed in the sandbox"],
  ["release/0.9", "protected", "ok", "ci #301 passed · 3 days ago"],
  ["anna/lease-jitter", "#44 · draft", "bad", "ci #316 failed · test (linux)"],
];

export const WATCH: [string, string][] = [
  ["Participating and mentions", "Only when you’re involved"],
  ["All activity", "Every change request, issue and release"],
  ["Failures and releases", "Runs that fail on main, and new releases"],
  ["Ignore", "Never, unless you’re mentioned"],
];

export const README_RUN = `<span class="d">$</span> bit clone lorx/lorx && cd lorx
<span class="d">$</span> cargo run -p lorx-server -- --dev
<span class="d">   Compiling</span> lorx-server v0.9.0
<span class="d">    Finished</span> dev profile in 41.2s
<span class="d">   Listening</span> on http://localhost:7070`;

export const INSIDE: [string, string][] = [
  ["lorx-server", "git over SSH and HTTPS, the API and the queue"],
  ["lorx-actions", "the planner that runs workflows as a DAG"],
  ["lorx-review", "the review engine and its findings"],
  ["lorx-runner", "warm pool runners with leases"],
];

export const CONTRIBUTORS = ["women-68", "women-21", "men-75", "women-44", "men-11"] as const;
