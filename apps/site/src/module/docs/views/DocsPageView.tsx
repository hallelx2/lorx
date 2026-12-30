import Link from "next/link";
import { NAV_LABEL, SECTIONS, docPath, docsHomePath } from "../nav";
import type { Doc } from "../content.server";
import { DocsSidebar } from "../components/DocsSidebar";
import { CodeCopy } from "../components/CodeCopy";
import { TocSpy } from "../components/TocSpy";
import { decorateDoc } from "../decorate";
import { INSTALL_FIG, WORKFLOW_FIG } from "../figures";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

const CHIPS: Record<string, string[]> = {
  "get-started/install": ["4 steps", "Linux, macOS and Windows", "needs git 2.x"],
  "bit/reference": ["12 commands", "bit 0.1.7", "--help on every command"],
};

export function DocsPageView({ doc, titles, prev, next, base = "/docs" }: { doc: Doc; titles: Record<string, string>; prev: Doc | null; next: Doc | null; base?: string }) {
  const section = SECTIONS.find((s) => s.id === doc.section);
  const home = docsHomePath(base);
  const here = docPath(doc.section, doc.page, base);
  const key = `${doc.section}/${doc.page}`;
  const html = decorateDoc(doc.section, doc.page, base ? doc.html : doc.html.replaceAll('href="/docs/', 'href="/').replaceAll('href="/docs"', 'href="/"'));
  const fig = key === "get-started/install" ? INSTALL_FIG : key === "ci/workflows" ? WORKFLOW_FIG : null;
  const chips = CHIPS[key] ?? [];
  return (
    <>
      <main id="main">
        <div className="dx-layout">
          <DocsSidebar titles={titles} current={here} base={base} />
          <article className="dx-article">
            <header className="dx-head">
              <p className="dx-crumbs">
                <Link href={home}>Docs</Link>
                <i>/</i>
                <span>{section?.title}</span>
              </p>
              <h1>{doc.title}</h1>
              {doc.description ? <p className="dek">{doc.description}</p> : null}
              {chips.length ? (
                <ul className="dx-chips">
                  {chips.map((c) => (
                    <li key={c}>{c}</li>
                  ))}
                </ul>
              ) : null}
            </header>
            {fig ? <div dangerouslySetInnerHTML={{ __html: fig }} /> : null}
            <div dangerouslySetInnerHTML={{ __html: html }} />
            <nav className="dx-pager" aria-label="Pages">
              {prev ? (
                <Link className="pg pg-prev" href={docPath(prev.section, prev.page, base)}>
                  <small>← Previous</small>
                  <b>{NAV_LABEL[`${prev.section}/${prev.page}`] ?? prev.title}</b>
                </Link>
              ) : (
                <span />
              )}
              {next ? (
                <Link className="pg pg-next" href={docPath(next.section, next.page, base)}>
                  <small>Next →</small>
                  <b>{NAV_LABEL[`${next.section}/${next.page}`] ?? next.title}</b>
                </Link>
              ) : null}
            </nav>
          </article>
          {doc.headings.length > 0 ? (
            <nav className="dt-toc" aria-label="On this page">
              <p className="dt-h">On this page</p>
              <ol>
                {doc.headings
                  .filter((h) => h.depth === 2)
                  .map((h, i) => (
                    <li key={h.id}>
                      <a href={`#${h.id}`} data-spy={h.id}>
                        <b>{String(i + 1).padStart(2, "0")}</b>
                        <span>{h.text}</span>
                      </a>
                    </li>
                  ))}
              </ol>
              <div className="dt-more">
                <a href={`${here}.md`}>This page as Markdown</a>
                <a href={`https://github.com/hallelx2/lorx/blob/main/apps/site/content/docs/${doc.section}/${doc.page}.md`}>Edit on GitHub ↗</a>
                <a href="#top">Back to top ↑</a>
              </div>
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
