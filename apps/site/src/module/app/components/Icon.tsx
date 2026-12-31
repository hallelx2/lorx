// The live components (reviews, comments, diffs, forms) name their icons by what they mean here;
// each is drawn with the dashboard's own glyph.
import { Ico, type Glyph } from "./Ico";

const GLYPH = {
  "d-fail": "warn",
  "d-okc": "check",
  "d-ok": "check",
  "d-file": "file",
  "d-copy": "copy",
  "d-x": "x",
  "d-shield": "shield",
  "d-history": "clock",
  "d-clock": "clock",
  "d-run": "clock",
  "d-wait": "clock",
  "d-lock": "lock",
  "d-chev-d": "chevD",
  "d-chev-r": "chevR",
  "d-plus": "plus",
  "d-key": "key",
  "d-trash": "trash",
  "d-tag": "tag",
  "d-edit": "edit",
  "d-swap": "rerun",
  "d-rerun": "rerun",
  "d-skip": "chevR",
  "d-list": "menu",
  "d-gear": "gear",
  "d-download": "download",
  "d-dots": "dots",
  "d-stop": "stop",
  "d-link": "link",
  "d-folder": "folder",
  "d-bot": "bot",
  "d-book-open": "book",
  "d-sparkle": "bolt",
  "d-eye-off": "x",
  "i-branch": "branch",
  "i-cr": "cr",
  "i-commit": "commit",
  "i-code": "file",
  "i-doc": "file",
  "i-merge": "merge",
  "i-runner": "runner",
  "i-review": "shield",
  "i-github": "github",
  "i-google": "google",
  "i-chat": "chat",
  "i-terminal": "term",
  "i-right": "chevR",
  "i-repo": "folder",
  "i-eye": "search",
  "i-search": "search",
  "i-users": "user",
  "i-actions": "runs",
} as const satisfies Record<string, Glyph>;

/** `sev-*` are the review's severity marks, drawn from its own sprite (review/components/SevIcons). */
export type IconId = keyof typeof GLYPH | `sev-${string}`;

export function Icon({ id, className, title }: { id: IconId; className?: string; title?: string }) {
  if (id.startsWith("sev-"))
    return (
      <svg className={className} aria-hidden="true">
        <use href={`#${id}`} />
      </svg>
    );
  return <Ico n={GLYPH[id as keyof typeof GLYPH]} className={className} title={title} />;
}
