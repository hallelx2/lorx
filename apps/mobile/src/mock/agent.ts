// Agent session 7f3b, from design-source/mobile/agent.html.
// Temporary fixture: replaced by the session event stream when the API lands (HAL-1455).
import type { IconId } from "@/ui/icons.generated";
import type { TermLine } from "@/ui/kit";

/** One step in the op log. `w` is prose where `backticks` mark code; `stat` is the muted +/− after it. */
export type Op = { v: string; ic: IconId; w: string; t: string; think?: boolean; out?: TermLine; stat?: string };

const sum = (tail: TermLine): TermLine => [["d", "     Summary"], ["", " "], ...tail];

export const OPS: Op[] = [
  { v: "read", ic: "i-eye", w: "Read `LX-127` and the failing example in it", t: "0:02" },
  { v: "search", ic: "i-search", w: "`expand_matrix` across the workspace, 3 hits", t: "0:09" },
  { v: "read", ic: "i-eye", w: "`crates/lorx-actions/src/matrix.rs`", t: "0:14" },
  { v: "think", ic: "d-sparkle", w: "needs: is resolved before the matrix is expanded, so each expanded job loses its edges.", t: "0:31", think: true },
  { v: "run", ic: "i-terminal", w: "`cargo nextest run -p lorx-actions`", t: "0:48", out: sum([["", "46 passed, "], ["e", "1 failed"]]) },
  { v: "snapshot", ic: "d-history", w: "s1 · before any edits", t: "1:02" },
  { v: "edit", ic: "d-edit", w: "`matrix.rs` expand before resolving needs", stat: "+9 −2", t: "2:40" },
  { v: "edit", ic: "d-edit", w: "`planner.rs` carry edges to every expanded job", stat: "+21 −6", t: "4:15" },
  { v: "write", ic: "d-file", w: "`tests/matrix_needs.rs` three cases, one per matrix shape", t: "6:02" },
  { v: "run", ic: "i-terminal", w: "`cargo nextest run -p lorx-actions`", t: "7:30", out: sum([["ok", "50 passed"], ["", ", 0 failed in 8.1s"]]) },
  { v: "snapshot", ic: "d-history", w: "s2 · tests pass", t: "7:41" },
  { v: "run", ic: "i-terminal", w: "`cargo clippy -- -D warnings`", t: "8:55", out: [["d", "    Finished"], ["", " 0 warnings"]] },
  { v: "edit", ic: "d-edit", w: "`docs/actions/matrix.md` say that needs: applies to every leg", t: "10:20" },
  { v: "snapshot", ic: "d-history", w: "s3 · ready to push", t: "11:48" },
];

/** How far into the log the session is when you first open it. */
export const START = 9;
/** The session had been running 12:04 when the design opens it. */
export const ELAPSED_MS = 724000;
/** The design adds one op every 2.6 s. */
export const STEP_MS = 2600;

export const DONE_OPS: Op[] = [
  { v: "push", ic: "i-commit", w: "`fix/lx-127` 3 commits, signed", t: "now" },
  { v: "open", ic: "i-cr", w: "**#48** Honour needs: on matrix jobs · review requested from you", t: "now" },
];
export const STOP_OP: Op = { v: "stop", ic: "d-stop", w: "Stopped by you. Sandbox shut down, snapshots kept.", t: "now" };

/** What the agent does when you ask for changes: your note, then a new case and a green run. */
export const askOps = (note: string): Op[] => [
  { v: "you", ic: "i-chat", w: note.replace(/`/g, "'"), t: "now" },
  { v: "think", ic: "d-sparkle", w: "Adding a case for that, then re-running the suite.", t: "now", think: true },
  { v: "edit", ic: "d-edit", w: "`tests/matrix_needs.rs` one more case", stat: "+11 −0", t: "now" },
  { v: "run", ic: "i-terminal", w: "`cargo nextest run -p lorx-actions`", t: "now", out: sum([["ok", "51 passed"], ["", ", 0 failed in 8.4s"]]) },
  { v: "snapshot", ic: "d-history", w: "s4 · with your change", t: "now" },
];

export const CHANGES: [path: string, stat: string, href?: string][] = [
  ["crates/lorx-actions/src/planner.rs", "+21 −6", "code.html?path=crates/lorx-actions/src/planner.rs"],
  ["crates/lorx-actions/src/matrix.rs", "+9 −2"],
  ["crates/lorx-actions/tests/matrix_needs.rs", "+34 −0 · new"],
  ["docs/actions/matrix.md", "+4 −1"],
];

export const ATTACH = "bit session attach 7f3b";
