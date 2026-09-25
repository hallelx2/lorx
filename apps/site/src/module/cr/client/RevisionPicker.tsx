"use client";
// Which files to show: the latest revision (the default), an earlier one, or only what changed
// since a revision (for re-reviewing after a push). The server renders each; this sets ?revision
// or ?since and stays on the Files tab.
import { usePathname, useRouter } from "next/navigation";
import { useTransition } from "react";

type Props = { revisions: { number: number; short: string; forced: boolean }[]; revision?: number; since?: number };

export function RevisionPicker({ revisions, revision, since }: Props) {
  const router = useRouter();
  const path = usePathname();
  const [pending, start] = useTransition();
  const latest = revisions[revisions.length - 1]?.number ?? 1;
  const value = since ? `since:${since}` : revision && revision !== latest ? `rev:${revision}` : "latest";
  const go = (v: string) => {
    const q = v.startsWith("since:") ? `?since=${v.slice(6)}` : v.startsWith("rev:") ? `?revision=${v.slice(4)}` : "";
    start(() => router.push(`${path}${q}#files`, { scroll: false }));
  };
  return (
    <span className="files-scope">
      <select className="sel" value={value} onChange={(e) => go(e.target.value)} aria-label="Which changes to show" disabled={pending}>
        <option value="latest">All changes (revision {latest})</option>
        {revisions
          .slice(0, -1)
          .reverse()
          .map((r) => (
            <option key={`rev:${r.number}`} value={`rev:${r.number}`}>
              As of revision {r.number} ({r.short}){r.forced ? ", force-pushed" : ""}
            </option>
          ))}
        {revisions
          .slice(0, -1)
          .reverse()
          .map((r) => (
            <option key={`since:${r.number}`} value={`since:${r.number}`}>
              Changes since revision {r.number}
            </option>
          ))}
      </select>
      {pending ? <span className="muted">Loading…</span> : null}
    </span>
  );
}
