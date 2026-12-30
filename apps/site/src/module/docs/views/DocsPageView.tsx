import Link from "next/link";
import { SECTIONS, docPath } from "../nav";
import type { Doc } from "../content.server";
import { DocsSidebar } from "../components/DocsSidebar";
import { CodeCopy } from "../components/CodeCopy";
import { TocSpy } from "../components/TocSpy";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export function DocsPageView({ doc, titles, prev, next }: { doc: Doc; titles: Record<string, string>; prev: Doc | null; next: Doc | null }) {
  const section = SECTIONS.find((s) => s.id === doc.section);
  const here = docPath(doc.section, doc.page);
  return (
    <>
      <main id="main">
        <div className="dx-layout">
          <DocsSidebar titles={titles} current={here} />
          <article className="dx-article">
            <header className="dx-head">
              <p className="dx-crumbs">
                <Link href="/docs">Docs</Link>
                <i>/</i>
                <span>{section?.title}</span>
              </p>
              <h1>{doc.title}</h1>
              {doc.description ? <p className="dek">{doc.description}</p> : null}
              <p className="raw-link">
                For agents: <a href={`${here}.md`}>this page as Markdown</a>
              </p>
            </header>
            <div className="prose" dangerouslySetInnerHTML={{ __html: doc.html }} />
            <nav className="dx-pager" aria-label="Pages">
              {prev ? (
                <Link className="pg pg-prev" href={docPath(prev.section, prev.page)}>
                  <small>← Previous</small>
                  <b>{prev.title}</b>
                </Link>
              ) : (
                <span />
              )}
              {next ? (
                <Link className="pg pg-next" href={docPath(next.section, next.page)}>
                  <small>Next →</small>
                  <b>{next.title}</b>
                </Link>
              ) : null}
            </nav>
          </article>
          {doc.headings.length > 0 ? (
            <nav className="dt-toc" aria-label="On this page">
              <p className="dt-h">On this page</p>
              <ol>
                {doc.headings.map((h) => (
                  <li key={h.id} className={h.depth === 3 ? "d3" : undefined}>
                    <a href={`#${h.id}`} data-spy={h.id}>
                      {h.text}
                    </a>
                  </li>
                ))}
              </ol>
            </nav>
          ) : null}
        </div>
      </main>
      <CodeCopy />
      <TocSpy />
      <PublicBehaviors bodyClass="v8d" />
    </>
  );
}
