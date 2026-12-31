import type { CSSProperties } from "react";
import { docsUrl } from "@/module/public/hosts.server";
/* Generated from the approved mockup 404.html. Shared chrome lives in PublicChrome. */
export const bodyClass = "";

export async function NotFoundMain() {
  return (
    <main id="main">
    <section className="nf">
      <p className="big">
        {"4"}
        <span>
          {"0"}
        </span>
        {"4"}
      </p>
      <img src="/site/3d/mark.png" width="900" height="900" alt="" />
      <h1>
        {"This page didn't pass."}
      </h1>
      <p className="dek" style={{"color":"#3a3a36"} as CSSProperties}>
        {"The link may be old, or the page moved."}
      </p>
      <div className="hero-actions">
        <a className="btn " href="/">
          <span className="btn-face">
            {"Back home"}
          </span>
        </a>
        <a className="btn btn-ghost" href={await docsUrl()}>
          <span className="btn-face">
            {"Read the docs"}
          </span>
        </a>
        <a className="btn btn-ghost" href="/benchmarks">
          <span className="btn-face">
            {"Benchmarks"}
          </span>
        </a>
      </div>
    </section>
    </main>
  );
}
