// One docs page (HAL-1715): the sections on the left, the article, and its contents on the right.
import Link from "next/link";
import css from "../styles";
import { SECTIONS, docPath } from "../nav";
import type { Doc } from "../content.server";
import { DocsNav } from "../components/DocsNav";
import { CodeCopy } from "../components/CodeCopy";

export function DocsPageView({ doc, titles, prev, next }: { doc: Doc; titles: Record<string, string>; prev: Doc | null; next: Doc | null }) {
  const section = SECTIONS.find((s) => s.id === doc.section);
  const here = docPath(doc.section, doc.page);
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css }} />
      <main id="main" className="container docs-shell" data-od-id="docs-page">
        <DocsNav titles={titles} current={here} />
        <article className="doc">
          <details className="docs-mnav">
            <summary>In the docs</summary>
            <DocsNav titles={titles} current={here} />
          </details>
          <header>
            <nav className="crumbs" aria-label="Breadcrumb">
              <Link href="/docs">Docs</Link>
              <span aria-hidden="true">/</span>
              <span>{section?.title}</span>
            </nav>
            <h1>{doc.title}</h1>
            {doc.description ? <p>{doc.description}</p> : null}
            <span className="raw-link">
              For agents: <a href={`${here}.md`}>this page as Markdown</a>
            </span>
          </header>
          <div className="prose" dangerouslySetInnerHTML={{ __html: doc.html }} />
          <nav className="doc-pager" aria-label="More docs">
            {prev ? (
              <Link href={docPath(prev.section, prev.page)} className="prev">
                <small>Previous</small>
                <b>{prev.title}</b>
              </Link>
            ) : null}
            {next ? (
              <Link href={docPath(next.section, next.page)} className="next">
                <small>Next</small>
                <b>{next.title}</b>
              </Link>
            ) : null}
          </nav>
        </article>
        {doc.headings.length > 1 ? (
          <nav className="docs-toc" aria-label="On this page">
            <b>On this page</b>
            {doc.headings.map((h) => (
              <a key={h.id} href={`#${h.id}`} className={h.depth === 3 ? "d3" : undefined}>
                {h.text}
              </a>
            ))}
          </nav>
        ) : null}
      </main>
      <CodeCopy />
    </>
  );
}
