// The docs home (HAL-1715), in the design's help-centre layout (design-source/site/docs.html,
// CSS ../../site/styles/docs): search across every page, the sections, the longer guides, and
// what agents can read. Each section and guide links to real pages.
import Link from "next/link";
import css from "@/module/site/styles/docs";
import { PageBehaviors } from "@/module/site/behaviors/PageBehaviors";
import { SECTIONS, docPath } from "../nav";
import { DocsSearch, type Entry } from "../components/DocsSearch";

export const docsHomeMeta = {
  title: "Docs · Lorx",
  description: "Docs for Lorx: install bit, host your code, write workflows, run CI and runners, change requests, the API, and using Lorx from agents.",
};

const GUIDES: [kicker: string, title: string, href: string, tone: string][] = [
  ["Get started", "Move from GitHub, pull requests and all", "/docs/get-started/move-from-github", "dark"],
  ["CI", "Write your first workflow", "/docs/ci/workflows", "violet"],
  ["Change requests", "Protect main and review every change", "/docs/change-requests/branch-rules", ""],
];

export function DocsHomeView({ index }: { index: Entry[] }) {
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css }} />
      <div className="glow soft" aria-hidden="true">
        <i className="g-base"></i>
        <i className="g-lilac"></i>
        <i className="g-violet"></i>
        <i className="g-peri"></i>
        <i className="g-peach"></i>
        <i className="g-mint"></i>
      </div>
      <main id="main">
        <header className="page-head container" data-od-id="docs-head" style={{ paddingBottom: "80px" }}>
          <nav className="crumbs" aria-label="Breadcrumb">
            <Link href="/">Home</Link>
            <span aria-hidden="true">/</span>
            <span aria-current="page">Docs</span>
          </nav>
          <h1 className="display">How can we help?</h1>
          <DocsSearch index={index} popular={["remote", "GitHub", "workflow", "bit run", "runner"]} />
        </header>

        <section className="container" id="help" data-od-id="docs-centre">
          <div className="cats" role="list" aria-label="Topics">
            {/* Agents have their own band below, which keeps the topics a full grid. */}
            {SECTIONS.filter((s) => s.id !== "agents").map((s) => (
              <Link key={s.id} className="cat" role="listitem" href={docPath(s.id, s.pages[0])} data-cat={s.id}>
                <span className="ico">
                  <svg aria-hidden="true">
                    <use href={`#${s.icon}`}></use>
                  </svg>
                </span>
                <b>{s.title}</b>
                <span>{s.blurb}</span>
              </Link>
            ))}
          </div>
        </section>

        <section className="section container guides" id="guides" data-od-id="docs-guides">
          <div className="sec-head">
            <div>
              <span className="tag">Guides</span>
              <h2 className="h2" style={{ marginTop: "20px" }}>
                Get more from Lorx
              </h2>
            </div>
            <div>
              <p className="body">Longer walkthroughs for the things people ask about most.</p>
            </div>
          </div>
          <div className="grid-3">
            {GUIDES.map(([kicker, title, href, tone]) => (
              <div key={href} className={`card ${tone} lift reveal`}>
                <span className="kicker" style={tone === "dark" ? { color: "var(--on-dark-2)" } : tone ? undefined : { color: "var(--accent-text)" }}>
                  {kicker}
                </span>
                <h3>{title}</h3>
                <Link className="link" href={href}>
                  Read guide{" "}
                  <svg aria-hidden="true">
                    <use href="#i-arrow"></use>
                  </svg>
                </Link>
              </div>
            ))}
          </div>
        </section>

        <section className="section container" data-od-id="docs-agents">
          <div className="help-band">
            <div>
              <h2>Using Lorx from an agent?</h2>
              <p>Install the Lorx skill, or point your agent at the docs as plain text.</p>
            </div>
            <div style={{ display: "flex", gap: "12px", flexWrap: "wrap" }}>
              <Link href="/docs/agents/overview" className="btn btn-accent btn-lg">
                Lorx for agents
              </Link>
              <a href="/llms.txt" className="btn btn-ghost btn-lg">
                llms.txt
              </a>
            </div>
          </div>
        </section>

        <section className="section container" data-od-id="docs-help">
          <div className="help-band">
            <div>
              <h2>Still stuck?</h2>
              <p>Write to us and a person will get back to you.</p>
            </div>
            <div style={{ display: "flex", gap: "12px", flexWrap: "wrap" }}>
              <Link href="/company#contact" className="btn btn-accent btn-lg">
                Contact us
              </Link>
            </div>
          </div>
        </section>
      </main>
      <PageBehaviors page="docs-live" />
    </>
  );
}
