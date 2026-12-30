"use client";

import Link from "next/link";
import { useEffect, useMemo, useRef, useState } from "react";
import type { Entry } from "./DocsSearch";

const norm = (s: string) => s.toLowerCase().normalize("NFKD").replace(/[\u0300-\u036f]/g, "");

function score(e: Entry, terms: string[]): number {
  const title = norm(e.title);
  const desc = norm(e.description);
  const words = norm(e.words);
  let s = 0;
  for (const t of terms) {
    if (title.includes(t)) s += 10;
    else if (desc.includes(t)) s += 4;
    else if (words.includes(t)) s += 1;
    else return 0;
  }
  return s;
}

export function DocsSearchDialog({ index }: { index: Entry[] }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const [q, setQ] = useState("");
  const terms = useMemo(() => norm(q).split(/\s+/).filter(Boolean), [q]);
  const results = useMemo(
    () =>
      terms.length
        ? index
            .map((e) => [e, score(e, terms)] as const)
            .filter(([, s]) => s > 0)
            .sort((a, b) => b[1] - a[1])
            .slice(0, 12)
            .map(([e]) => e)
        : index.slice(0, 8),
    [index, terms],
  );

  useEffect(() => {
    const open = () => {
      dialog.current?.showModal();
      input.current?.focus();
    };
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        open();
      }
    };
    const onClick = (e: MouseEvent) => {
      if ((e.target as HTMLElement).closest("[data-search-open]")) open();
    };
    document.addEventListener("keydown", onKey);
    document.addEventListener("click", onClick);
    return () => {
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("click", onClick);
    };
  }, []);

  return (
    <dialog id="search-dialog" className="search-dialog" aria-label="Search docs" ref={dialog}>
      <input ref={input} id="docs-search-input" type="search" placeholder="Search docs" aria-label="Search docs" value={q} onChange={(e) => setQ(e.target.value)} />
      <ul id="search-results">
        {results.map((r) => (
          <li key={r.href}>
            <Link href={r.href} onClick={() => dialog.current?.close()}>
              <span>{r.title}</span>
              <small>{r.section}</small>
            </Link>
          </li>
        ))}
        {terms.length && results.length === 0 ? <li>Nothing matches that search.</li> : null}
      </ul>
    </dialog>
  );
}
