import Link from "next/link";
import { DocsSidebar } from "../components/DocsSidebar";
import type { Entry } from "../components/DocsSearch";
import { HOME_ART } from "../figures";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const docsHomeMeta = {
  title: "Docs · Lorx",
  description: "Docs for Lorx: install bit, host your code, write workflows, run CI and runners, change requests, the API, and using Lorx from agents.",
};

const GUIDES = [
  { href: "/docs/get-started/install", kicker: "Get started", title: "Install bit", blurb: "Install the command line, sign in, and push your first repository.", art: 0 },
  { href: "/docs/ci/workflows", kicker: "CI", title: "Workflow files", blurb: "workflow", art: 1 },
  { href: "/docs/bit/reference", kicker: "bit", title: "Command reference", blurb: "Every bit command and option, from bit 0.1.7.", art: 2 },
  { href: "/docs/ci/runners", kicker: "Self-host", title: "Runners and self-hosting", blurb: "runners", art: 3 },
];

const BROWSE = [
  { href: "/docs/get-started/move-from-github", title: "Move from GitHub", blurb: "Bring history, branches and tags, and pull requests with comments and reviews.", art: 4 },
  { href: "/docs/agents/overview", title: "Lorx for agents", blurb: "A skill, plain-text docs, commands with JSON output, and the MCP endpoint.", art: 5 },
];

function Art({ index }: { index: number }) {
  return <span className="dh-art" dangerouslySetInnerHTML={{ __html: HOME_ART[index] }} />;
}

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
                  <svg viewBox="0 0 16 16" aria-hidden="true">
                    <circle cx="7" cy="7" r="4.6" fill="none" stroke="currentColor" strokeWidth="1.4" />
                    <path d="m10.4 10.4 3.4 3.4" stroke="currentColor" strokeWidth="1.4" />
                  </svg>
                  <span>Search the docs</span>
                  <kbd>Ctrl K</kbd>
                </button>
                <i className="dh-sc s1" />
                <i className="dh-sc s2" />
                <i className="dh-sc s3" />
                <i className="dh-sc s4" />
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
                {GUIDES.map((g) => (
                  <Link key={g.href} className="dh-card dh-big" href={g.href}>
                    <Art index={g.art} />
                    <span className="dh-txt">
                      <small>{g.kicker}</small>
                      <b>{g.title}</b>
                      <span>
                        {g.blurb === "workflow" ? (
                          <>
                            Every key a job in <code>.lorx/actions/*.yml</code> takes, and what it does.
                          </>
                        ) : g.blurb === "runners" ? (
                          <>
                            Run <code>lorx serve</code> yourself and register runners.
                          </>
                        ) : (
                          g.blurb
                        )}
                      </span>
                    </span>
                    <i className="dh-go" aria-hidden="true">
                      →
                    </i>
                  </Link>
                ))}
              </div>
            </section>
            <section className="dh-sec">
              <p className="dh-k">Browse</p>
              <div className="dh-grid dh-two">
                {BROWSE.map((g) => (
                  <Link key={g.href} className="dh-card" href={g.href}>
                    <Art index={g.art} />
                    <span className="dh-txt">
                      <b>{g.title}</b>
                      <span>{g.blurb}</span>
                    </span>
                    <i className="dh-go" aria-hidden="true">
                      →
                    </i>
                  </Link>
                ))}
              </div>
            </section>
            <nav className="dx-pager" aria-label="Pages">
              <span />
              <Link className="pg pg-next" href="/docs/get-started/install">
                <small>Next →</small>
                <b>Install bit</b>
              </Link>
            </nav>
          </article>
        </div>
      </main>
      <PublicBehaviors bodyClass="v8d v8d-home" />
    </>
  );
}
