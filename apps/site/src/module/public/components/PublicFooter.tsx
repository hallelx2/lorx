import Link from "next/link";
import { docsUrl } from "../hosts.server";
import { Brand } from "./Brand";

export async function PublicFooter() {
  const docs = await docsUrl();
  const COLS: [string, [string, string][]][] = [
    ["Product", [["How it works", "/product"], ["Benchmarks", "/benchmarks"], ["bit CLI", "/bit"], ["Runners and self-hosting", "/runners"], ["Pricing", "/pricing"]]],
    ["Developers", [["Documentation", docs], ["Getting started", await docsUrl("get-started/install")], ["Workflow reference", await docsUrl("ci/workflows")], ["bit reference", await docsUrl("bit/reference")], ["MCP endpoint", "/integrations#mcp"]]],
    ["Integrations", [["GitHub CI bridge", "/integrations#github"], ["Hosted MCP", "/integrations#mcp"], ["Move from GitHub", await docsUrl("get-started/move-from-github")], ["Agents", await docsUrl("agents/overview")]]],
    ["Company", [["About and open source", "/about"], ["Changelog", "/changelog"], ["Contact", "/about#contact"], ["Security", "/about#security"]]],
    ["Legal", [["Licence (AGPL-3.0)", "https://github.com/hallelx2/lorx/blob/main/LICENSE"], ["Privacy", "/privacy"], ["Terms", "/terms"], ["Commercial licence", "/about#licence"]]],
  ];
  return (
    <footer className="site-foot">
      <svg className="foot-cut" viewBox="0 0 1440 64" preserveAspectRatio="none" aria-hidden="true">
        <path fill="var(--paper)" d="M0 0 H1440 V0 L1440 18 H760 L724 50 H560 L524 18 H0 Z" />
      </svg>
      <div className="foot-inner">
        <div className="foot-top">
          <div>
            <p className="kicker">Install bit</p>
            <h2>
              Stop running what <em>already passed.</em>
            </h2>
          </div>
          <div className="foot-cta">
            <div className="cmd">
              <code id="foot-cmd">curl -fsSL https://bit.lorx.space/install.sh | sh</code>
              <button type="button" className="copy" data-copy="#foot-cmd">
                Copy
              </button>
            </div>
            <div className="foot-cta-row">
              <Link className="btn btn-light" href="/sign-up">
                <span className="btn-face">Create an account</span>
              </Link>
              <Link className="btn btn-outline" href="/runners">
                <span className="btn-face">Self-host Lorx</span>
              </Link>
            </div>
          </div>
        </div>
        <div className="foot-cols">
          <div className="foot-about">
            <Brand />
            <p>An open-source code forge with CI built in. Written in Rust. Git hosting, change requests, CI and review in one binary.</p>
          </div>
          {COLS.map(([title, items]) => (
            <div key={title}>
              <h3>{title}</h3>
              {items.map(([label, href]) =>
                href.startsWith("http") ? (
                  <a key={label} href={href}>
                    {label}
                  </a>
                ) : (
                  <Link key={label} href={href}>
                    {label}
                  </Link>
                ),
              )}
            </div>
          ))}
        </div>
        <div className="foot-word" aria-hidden="true">
          <p className="wm">
            Lor<span>x</span>
          </p>
          <img src="/site/3d/mark-light.png" width="900" height="900" alt="" />
        </div>
        <div className="foot-meta">
          <div className="meta-group">
            <span>
              <i className="dot" aria-hidden="true" />
              lorx.space · git.lorx.space
            </span>
            <span>bit 0.1.7</span>
            <span>Hosted runs: coming soon</span>
          </div>
          <div className="meta-group">
            <span>AGPL-3.0-only</span>
            <span>Written in Rust</span>
            <a href="mailto:hello@lorx.space">hello@lorx.space</a>
            <a href="#top">Back to top ↑</a>
          </div>
        </div>
      </div>
    </footer>
  );
}
