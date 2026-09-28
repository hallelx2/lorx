"use client";

// Search across every docs page (HAL-1715), in the design's search box and results list. The
// index (titles, descriptions, headings and text) is built on the server and handed in.
import { useEffect, useMemo, useRef, useState } from "react";
import Link from "next/link";

export type Entry = { href: string; title: string; description: string; section: string; words: string };

const norm = (s: string) => s.toLowerCase().normalize("NFKD").replace(/[̀-ͯ]/g, "");

/** Every word must appear; titles and headings count most. */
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

export function DocsSearch({ index, popular }: { index: Entry[]; popular: string[] }) {
  const [q, setQ] = useState("");
  const input = useRef<HTMLInputElement>(null);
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
        : [],
    [index, terms],
  );

  // "/" focuses the search, as the box's hint says.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (e.key === "/" && !(t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable))) {
        e.preventDefault();
        input.current?.focus();
      }
    };
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  }, []);

  return (
    <>
      <div className="search" role="search">
        <svg aria-hidden="true">
          <use href="#i-search"></use>
        </svg>
        <label htmlFor="q" className="sr-only">
          Search the docs
        </label>
        <input
          ref={input}
          id="q"
          type="search"
          placeholder="Search for remotes, workflows, change requests…"
          autoComplete="off"
          value={q}
          onChange={(e) => setQ(e.target.value)}
          aria-controls="doc-results"
        />
        <kbd>/</kbd>
      </div>
      <p className="popular">
        Popular:{" "}
        {popular.map((p) => (
          <button key={p} type="button" onClick={() => setQ(p)}>
            {p}
          </button>
        ))}
      </p>
      <div id="doc-results" aria-live="polite">
        {terms.length ? (
          results.length ? (
            <div className="articles" data-results="">
              {results.map((r) => (
                <Link key={r.href} className="article" href={r.href}>
                  <span>
                    <b>{r.title}</b>
                    <small>
                      {r.section} · {r.description}
                    </small>
                  </span>
                  <svg aria-hidden="true">
                    <use href="#i-right"></use>
                  </svg>
                </Link>
              ))}
            </div>
          ) : (
            <div className="no-results show" data-none="">
              <h3 className="h3">Nothing matches that search</h3>
              <p className="body" style={{ marginTop: "10px" }}>
                Try a different word, or <Link href="/company#contact" className="link">contact our team</Link>.
              </p>
            </div>
          )
        ) : null}
      </div>
    </>
  );
}
