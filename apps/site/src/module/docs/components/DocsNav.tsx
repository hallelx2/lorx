// The docs' sections and pages, for the sidebar (and, on a phone, the "In the docs" menu).
import Link from "next/link";
import { SECTIONS, docPath } from "../nav";

export function DocsNav({ titles, current }: { titles: Record<string, string>; current: string }) {
  return (
    <nav className="docs-side" aria-label="Docs">
      {SECTIONS.map((s) => (
        <div key={s.id}>
          <h2>{s.title}</h2>
          {s.pages.map((p) => {
            const href = docPath(s.id, p);
            return (
              <Link key={p} href={href} aria-current={href === current ? "page" : undefined}>
                {titles[`${s.id}/${p}`] ?? p}
              </Link>
            );
          })}
        </div>
      ))}
    </nav>
  );
}
