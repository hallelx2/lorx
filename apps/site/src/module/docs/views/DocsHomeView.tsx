import Link from "next/link";
import { SECTIONS, docPath } from "../nav";
import { DocsSidebar } from "../components/DocsSidebar";
import type { Entry } from "../components/DocsSearch";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const docsHomeMeta = {
  title: "Docs · Lorx",
  description: "Docs for Lorx: install bit, host your code, write workflows, run CI and runners, change requests, the API, and using Lorx from agents.",
};

export function DocsHomeView({ index, titles }: { index: Entry[]; titles: Record<string, string> }) {
  return (
    <>
      <main id="main">
        <div className="dx-layout dx-homegrid">
          <DocsSidebar titles={titles} current="/docs" />
          <article className="dx-article dx-home">
            <header className="dh-hero">
              <p className="dx-crumbs">
                <span>Documentation</span>
              </p>
              <h1>
                Build, test and review <em>on Lorx.</em>
              </h1>
              <p className="dek">
                Lorx is a git-compatible code forge with CI built in. Start with bit, write workflows in <code>.lorx/actions</code>, and run them on your machine or your runners.
              </p>
              <div className="dh-plate">
                <button type="button" className="dh-search" data-search-open>
                  <span>Search the docs</span>
                  <kbd>Ctrl K</kbd>
                </button>
              </div>
            </header>
            <section className="dh-sec">
              <p className="dh-k">Start here</p>
              <div className="dp-path">
                <Link className="dp-step" href="/docs/get-started/install">
                  <em>01</em>
                  <b>Install bit</b>
                  <span>
                    curl or irm, then <code>bit auth login</code>.
                  </span>
                </Link>
                <Link className="dp-step" href="/docs/ci/workflows">
                  <em>02</em>
                  <b>Write a workflow</b>
                  <span>
                    A YAML file in <code>.lorx/actions/</code>.
                  </span>
                </Link>
                <Link className="dp-step" href="/docs/ci/run-locally">
                  <em>03</em>
                  <b>Run it locally</b>
                  <span>
                    <code>bit run</code> runs CI on your machine.
                  </span>
                </Link>
              </div>
            </section>
            <section className="dh-sec">
              <p className="dh-k">Guides and reference</p>
              <div className="dh-grid">
                {SECTIONS.map((s) => (
                  <Link key={s.id} className="dh-card" href={docPath(s.id, s.pages[0])}>
                    <span className="dh-txt">
                      <small>{s.title}</small>
                      <b>{titles[`${s.id}/${s.pages[0]}`] ?? s.pages[0]}</b>
                      <span>{s.blurb}</span>
                    </span>
                    <i className="dh-go" aria-hidden="true">
                      →
                    </i>
                  </Link>
                ))}
              </div>
            </section>
            <p className="note dh-note">
              {index.length} pages. Search with Ctrl K.
            </p>
          </article>
        </div>
      </main>
      <PublicBehaviors bodyClass="v8d v8d-home" />
    </>
  );
}
