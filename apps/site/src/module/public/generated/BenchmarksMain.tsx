import type { CSSProperties } from "react";
import { BenchMark } from "@/module/public/components/BenchMark";
import { docsUrl } from "@/module/public/hosts.server";
/* Generated from the approved mockup benchmarks.html. Shared chrome lives in PublicChrome. */
export const bodyClass = "v7 v8b";

export async function BenchmarksMain() {
  return (
    <main id="main">
    <section className="bx-hero">
      <div className="bx-in">
        <p className="bx-crumb">
          {"Benchmarks"}
        </p>
        <h1>
          {"Fastest in "}
          <em>
            {"20 of 24"}
          </em>
          {" tests."}
        </h1>
        <p className="bx-dek">
          {"Lorx compared with act, Forgejo Actions and GitLab Runner on four real projects: ripgrep, Express, Flask and Cobra. Median (p50) wall time per run, 3 runs per test, one 4 vCPU machine, 30 Dec 2026."}
        </p>
        <div className="bx-stats">
          <div>
            <b className="g">
              {"20 / 24"}
            </b>
            <span>
              {"tests with lowest p50"}
            </span>
          </div>
          <div>
            <b>
              {"4"}
            </b>
            <span>
              {"tests where act was faster"}
            </span>
          </div>
          <div>
            <b>
              {"72 / 72"}
            </b>
            <span>
              {"Lorx runs succeeded"}
            </span>
          </div>
          <div>
            <b>
              {"50.5 min"}
            </b>
            <span>
              {"total measured Lorx time"}
            </span>
          </div>
        </div>
        <div className="bx-actions">
          <a className="btn" href={await docsUrl("get-started/install")}>
            <span className="btn-face">
              {"Run it yourself"}
            </span>
          </a>
          <a className="btn btn-ghost" href="/runners">
            <span className="btn-face">
              {"Self-host"}
            </span>
          </a>
        </div>
      </div>
    </section>
    <section className="bx-tests" id="tests">
      <div className="bx-in">
        <p className="bx-crumb">
          {"All 24 tests"}
        </p>
        <h2>
          {"Every test, "}
          <em>
            {"every system."}
          </em>
        </h2>
        <p className="bx-lead">
          {"p50 seconds over 3 runs. Lower is faster. Lorx bars are lifted forward."}
        </p>
      </div>
      <div className="bx-wide">
        <div className="dk">
          <input type="radio" name="dkp" id="dk-ripgrep" className="dk-r" defaultChecked />
          <input type="radio" name="dkp" id="dk-express" className="dk-r" />
          <input type="radio" name="dkp" id="dk-flask" className="dk-r" />
          <input type="radio" name="dkp" id="dk-cobra" className="dk-r" />
          <div className="dk-tabs" role="tablist" aria-label="Project">
            <label htmlFor="dk-ripgrep" className="dk-tab t-ripgrep">
              <b>
                <BenchMark name="ripgrep" />
                {"ripgrep"}
              </b>
              <span>
                {"Rust · Lorx fastest in 6 of 6"}
              </span>
            </label>
            <label htmlFor="dk-express" className="dk-tab t-express">
              <b>
                <BenchMark name="express" />
                {"express"}
              </b>
              <span>
                {"JavaScript · Lorx fastest in 4 of 6"}
              </span>
            </label>
            <label htmlFor="dk-flask" className="dk-tab t-flask">
              <b>
                <BenchMark name="flask" />
                {"flask"}
              </b>
              <span>
                {"Python · Lorx fastest in 6 of 6"}
              </span>
            </label>
            <label htmlFor="dk-cobra" className="dk-tab t-cobra">
              <b>
                <BenchMark name="cobra" />
                {"cobra"}
              </b>
              <span>
                {"Go · Lorx fastest in 4 of 6"}
              </span>
            </label>
          </div>
          <div className="dk-scenes">
            <div className="dk-scene p-ripgrep" role="table" aria-label="ripgrep: p50 seconds per test and system">
              <div className="dk-head" aria-hidden="true">
                <span>
                  {"Test"}
                </span>
                <span className="bt-lx">
                  <BenchMark name="Lorx" />
                  {"Lorx"}
                </span>
                <span className="">
                  <BenchMark name="act" />
                  {"act"}
                </span>
                <span className="">
                  <BenchMark name="Forgejo Actions" />
                  {"Forgejo Actions"}
                </span>
                <span className="">
                  <BenchMark name="GitLab Runner" />
                  {"GitLab Runner"}
                </span>
                <span>
                  {"Lorx vs best other"}
                </span>
              </div>
              <div className="dk-rows" role="rowgroup">
                <div className="dr" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"pipeline"}
                    </b>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"25.2px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"132.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"25.6px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"135.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"28.4px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"154.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"193.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"2%"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr pair" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"pipeline"}
                    </b>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"13.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"38.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"29.9px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"133.3"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"155.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"24.8px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"104.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"2.7×"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"matrix"}
                    </b>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"26.3px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"123.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"28.3px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"135.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"33.3px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"165.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"169.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"9%"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr pair" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"matrix"}
                    </b>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"25.6px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"130.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"25.8px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"132.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"29.5px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"156.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"186.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"1%"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"monorepo"}
                    </b>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"25.5px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"62.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"27.7px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"70.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"31.3px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"81.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"90.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"10%"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr pair" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"monorepo"}
                    </b>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"6.3px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"0.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"29.7px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"65.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"77.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"7.9px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"5.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"6.4×"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
              </div>
            </div>
            <div className="dk-scene p-express" role="table" aria-label="express: p50 seconds per test and system">
              <div className="dk-head" aria-hidden="true">
                <span>
                  {"Test"}
                </span>
                <span className="bt-lx">
                  <BenchMark name="Lorx" />
                  {"Lorx"}
                </span>
                <span className="">
                  <BenchMark name="act" />
                  {"act"}
                </span>
                <span className="">
                  <BenchMark name="Forgejo Actions" />
                  {"Forgejo Actions"}
                </span>
                <span className="">
                  <BenchMark name="GitLab Runner" />
                  {"GitLab Runner"}
                </span>
                <span>
                  {"Lorx vs best other"}
                </span>
              </div>
              <div className="dk-rows" role="rowgroup">
                <div className="dr" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"pipeline"}
                    </b>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="dt bt-lx" role="cell" style={{"--d":"30.5px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"55.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot bt-win" role="cell" style={{"--d":"28.4px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"50.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"33.6px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"62.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"63.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl dn">
                      <b>
                        {"9%"}
                      </b>
                      {" slower"}
                    </span>
                  </div>
                </div>
                <div className="dr pair" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"pipeline"}
                    </b>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"23.9px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"37.5"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"26.8px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"43.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"33.6px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"57.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"58.5"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"1.2×"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"matrix"}
                    </b>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"20.3px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"28.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"20.6px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"29.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"55.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"33.1px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"54.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"2%"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr pair" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"matrix"}
                    </b>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="dt bt-lx" role="cell" style={{"--d":"22.5px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"26.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot bt-win" role="cell" style={{"--d":"20.5px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"22.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"33.5px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"43.5"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"44.3"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl dn">
                      <b>
                        {"14%"}
                      </b>
                      {" slower"}
                    </span>
                  </div>
                </div>
                <div className="dr" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"monorepo"}
                    </b>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"25.1px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"22.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"26.3px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"24.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"33.3px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"32.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"33.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"6%"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr pair" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"monorepo"}
                    </b>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"6.9px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"0.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"25.6px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"17.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"25.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"10.4px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"4.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"5.0×"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
              </div>
            </div>
            <div className="dk-scene p-flask" role="table" aria-label="flask: p50 seconds per test and system">
              <div className="dk-head" aria-hidden="true">
                <span>
                  {"Test"}
                </span>
                <span className="bt-lx">
                  <BenchMark name="Lorx" />
                  {"Lorx"}
                </span>
                <span className="">
                  <BenchMark name="act" />
                  {"act"}
                </span>
                <span className="">
                  <BenchMark name="Forgejo Actions" />
                  {"Forgejo Actions"}
                </span>
                <span className="">
                  <BenchMark name="GitLab Runner" />
                  {"GitLab Runner"}
                </span>
                <span>
                  {"Lorx vs best other"}
                </span>
              </div>
              <div className="dk-rows" role="rowgroup">
                <div className="dr" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"pipeline"}
                    </b>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"24.2px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"33.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"26.6px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"38.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"52.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"33.2px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"50.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"12%"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr pair" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"pipeline"}
                    </b>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"24.2px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"33.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"27.1px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"38.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"50.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"33.4px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"49.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"1.2×"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"matrix"}
                    </b>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"16.9px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"14.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"18.6px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"17.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"37.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"32.3px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"35.5"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"1.2×"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr pair" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"matrix"}
                    </b>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"16.6px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"14.3"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"18.1px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"16.3"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"37.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"32.3px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"35.3"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"12%"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"monorepo"}
                    </b>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"22.6px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"14.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"23.5px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"14.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"23.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"33.8px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"23.5"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"5%"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr pair" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"monorepo"}
                    </b>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"7.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"0.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"23.4px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"14.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"23.5"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"12.1px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"5.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"6.3×"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
              </div>
            </div>
            <div className="dk-scene p-cobra" role="table" aria-label="cobra: p50 seconds per test and system">
              <div className="dk-head" aria-hidden="true">
                <span>
                  {"Test"}
                </span>
                <span className="bt-lx">
                  <BenchMark name="Lorx" />
                  {"Lorx"}
                </span>
                <span className="">
                  <BenchMark name="act" />
                  {"act"}
                </span>
                <span className="">
                  <BenchMark name="Forgejo Actions" />
                  {"Forgejo Actions"}
                </span>
                <span className="">
                  <BenchMark name="GitLab Runner" />
                  {"GitLab Runner"}
                </span>
                <span>
                  {"Lorx vs best other"}
                </span>
              </div>
              <div className="dk-rows" role="rowgroup">
                <div className="dr" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"pipeline"}
                    </b>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="dt bt-lx" role="cell" style={{"--d":"29.9px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"47.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot bt-win" role="cell" style={{"--d":"27.3px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"42.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"55.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"33.6px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"55.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl dn">
                      <b>
                        {"12%"}
                      </b>
                      {" slower"}
                    </span>
                  </div>
                </div>
                <div className="dr pair" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"pipeline"}
                    </b>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"7.9px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"2.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"26.2px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"30.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"41.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"19.8px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"20.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"7.1×"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"matrix"}
                    </b>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"24.9px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"36.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"25.8px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"38.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"54.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"33.7px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"54.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"5%"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr pair" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"matrix"}
                    </b>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="dt bt-lx" role="cell" style={{"--d":"33.9px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"22.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot bt-win" role="cell" style={{"--d":"20.5px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"11.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"33.7px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"22.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"22.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl dn">
                      <b>
                        {"93%"}
                      </b>
                      {" slower"}
                    </span>
                  </div>
                </div>
                <div className="dr" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"monorepo"}
                    </b>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"23.2px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"20.3"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"24.9px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"22.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"33.2px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"32.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"32.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"9%"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
                <div className="dr pair" role="row">
                  <div className="dr-l" role="rowheader">
                    <b>
                      {"monorepo"}
                    </b>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="dt bt-lx bt-win" role="cell" style={{"--d":"7.5px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Lorx" />
                      {"Lorx"}
                    </span>
                    <b>
                      {"0.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <em className="dt-f">
                      {"fastest"}
                    </em>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"19.5px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="act" />
                      {"act"}
                    </span>
                    <b>
                      {"7.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="Forgejo" />
                      {"Forgejo"}
                    </span>
                    <b>
                      {"15.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dt ot" role="cell" style={{"--d":"15.2px"} as CSSProperties}>
                    <span className="dt-s">
                      <BenchMark name="GitLab" />
                      {"GitLab"}
                    </span>
                    <b>
                      {"5.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                  </div>
                  <div className="dr-d" role="cell">
                    <span className="dl up">
                      <b>
                        {"6.2×"}
                      </b>
                      {" faster"}
                    </span>
                  </div>
                </div>
              </div>
            </div>
          </div>
          <div className="dk-tot" role="table" aria-label="All 24 tests summed">
            <div className="dr tot" role="row">
              <div className="dr-l" role="rowheader">
                <b>
                  {"All 24 tests"}
                </b>
                <span className="bt-md">
                  {"summed"}
                </span>
              </div>
              <div className="dt bt-lx bt-win" role="cell" style={{"--d":"24.1px"} as CSSProperties}>
                <span className="dt-s">
                  {"Lorx"}
                </span>
                <b>
                  {"50.5"}
                  <small>
                    {" min"}
                  </small>
                </b>
                <span className="dt-c">
                  {"$0.124 compute"}
                </span>
              </div>
              <div className="dt ot" role="cell" style={{"--d":"27.5px"} as CSSProperties}>
                <span className="dt-s">
                  {"act"}
                </span>
                <b>
                  {"60.0"}
                  <small>
                    {" min"}
                  </small>
                </b>
                <span className="dt-c">
                  {"$0.147 compute"}
                </span>
              </div>
              <div className="dt ot" role="cell" style={{"--d":"34.0px"} as CSSProperties}>
                <span className="dt-s">
                  {"Forgejo"}
                </span>
                <b>
                  {"78.1"}
                  <small>
                    {" min"}
                  </small>
                </b>
                <span className="dt-c">
                  {"$0.192 compute"}
                </span>
              </div>
              <div className="dt ot" role="cell" style={{"--d":"31.6px"} as CSSProperties}>
                <span className="dt-s">
                  {"GitLab"}
                </span>
                <b>
                  {"71.4"}
                  <small>
                    {" min"}
                  </small>
                </b>
                <span className="dt-c">
                  {"$0.176 compute"}
                </span>
              </div>
              <div className="dr-d" role="cell">
                <span className="dl up">
                  <b>
                    {"1.19×"}
                  </b>
                  {" faster"}
                </span>
              </div>
            </div>
          </div>
        </div>
        <details className="bt-alltab">
          <summary>
            <span>
              {"Every number as a table"}
            </span>
            <em>
              {"24 tests × 4 systems, with totals"}
            </em>
          </summary>
          <div className="bt-slabs" role="table" aria-label="p50 wall time in seconds for 24 tests across Lorx, act, Forgejo Actions and GitLab Runner">
            <div className="bt-stack">
              <div className="sl-head" aria-hidden="true">
                <span>
                  {"Test"}
                </span>
                <span className="bt-lx">
                  <BenchMark name="Lorx" />
                  {"Lorx"}
                </span>
                <span className="">
                  <BenchMark name="act" />
                  {"act"}
                </span>
                <span className="">
                  <BenchMark name="Forgejo Actions" />
                  {"Forgejo Actions"}
                </span>
                <span className="">
                  <BenchMark name="GitLab Runner" />
                  {"GitLab Runner"}
                </span>
                <span>
                  {"Lowest p50"}
                </span>
              </div>
              <div className="sl-grp" role="rowgroup" style={{"--g":"0"} as CSSProperties}>
                <div className="sl-cap">
                  <b>
                    <BenchMark name="ripgrep" />
                    {"ripgrep"}
                  </b>
                  <span>
                    {"Rust"}
                  </span>
                  <em>
                    {"bar scale: 0–193 s"}
                  </em>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"pipeline"}
                    </span>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"132.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"68.52%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"135.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"70.07%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"154.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"79.83%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"193.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"100.00%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"pipeline"}
                    </span>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"38.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"20.10%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"133.3"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"69.09%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"155.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"80.79%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"104.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"54.25%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"matrix"}
                    </span>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"123.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"63.84%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"135.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"70.17%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"165.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"85.99%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"169.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"88.06%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"matrix"}
                    </span>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"130.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"67.74%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"132.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"68.44%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"156.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"81.28%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"186.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"96.83%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"monorepo"}
                    </span>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"62.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"32.60%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"70.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"36.33%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"81.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"42.31%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"90.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"46.84%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"monorepo"}
                    </span>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"0.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"0.60%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"65.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"34.15%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"77.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"40.40%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"5.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"2.68%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
              </div>
              <div className="sl-grp" role="rowgroup" style={{"--g":"1"} as CSSProperties}>
                <div className="sl-cap">
                  <b>
                    <BenchMark name="express" />
                    {"express"}
                  </b>
                  <span>
                    {"JavaScript"}
                  </span>
                  <em>
                    {"bar scale: 0–63 s"}
                  </em>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"pipeline"}
                    </span>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx" role="cell" data-sys="Lorx">
                    <b>
                      {"55.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"87.52%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell bt-win" role="cell" data-sys="act">
                    <b>
                      {"50.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"80.05%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"62.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"98.54%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"63.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"100.00%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"act"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"pipeline"}
                    </span>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"37.5"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"59.51%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"43.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"68.96%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"57.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"91.49%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"58.5"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"92.88%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"matrix"}
                    </span>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"28.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"45.12%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"29.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"46.23%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"55.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"88.59%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"54.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"85.81%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"matrix"}
                    </span>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx" role="cell" data-sys="Lorx">
                    <b>
                      {"26.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"41.61%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell bt-win" role="cell" data-sys="act">
                    <b>
                      {"22.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"36.37%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"43.5"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"69.10%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"44.3"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"70.40%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"act"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"monorepo"}
                    </span>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"22.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"36.29%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"24.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"38.72%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"32.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"51.89%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"33.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"53.32%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"monorepo"}
                    </span>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"0.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"1.30%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"17.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"28.36%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"25.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"40.61%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"4.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"6.45%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
              </div>
              <div className="sl-grp" role="rowgroup" style={{"--g":"2"} as CSSProperties}>
                <div className="sl-cap">
                  <b>
                    <BenchMark name="flask" />
                    {"flask"}
                  </b>
                  <span>
                    {"Python"}
                  </span>
                  <em>
                    {"bar scale: 0–52 s"}
                  </em>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"pipeline"}
                    </span>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"33.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"65.01%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"38.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"73.59%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"52.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"100.00%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"50.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"97.24%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"pipeline"}
                    </span>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"33.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"63.26%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"38.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"73.31%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"50.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"97.34%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"49.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"95.33%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"matrix"}
                    </span>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"14.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"28.20%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"17.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"32.58%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"37.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"72.43%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"35.5"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"68.07%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"matrix"}
                    </span>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"14.3"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"27.45%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"16.3"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"31.24%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"37.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"72.18%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"35.3"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"67.72%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"monorepo"}
                    </span>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"14.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"26.86%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"14.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"28.34%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"23.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"45.44%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"23.5"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"45.10%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"monorepo"}
                    </span>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"0.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"1.57%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"14.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"28.01%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"23.5"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"45.07%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"5.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"9.84%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
              </div>
              <div className="sl-grp" role="rowgroup" style={{"--g":"3"} as CSSProperties}>
                <div className="sl-cap">
                  <b>
                    <BenchMark name="cobra" />
                    {"cobra"}
                  </b>
                  <span>
                    {"Go"}
                  </span>
                  <em>
                    {"bar scale: 0–56 s"}
                  </em>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"pipeline"}
                    </span>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx" role="cell" data-sys="Lorx">
                    <b>
                      {"47.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"85.35%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell bt-win" role="cell" data-sys="act">
                    <b>
                      {"42.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"76.14%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"55.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"100.00%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"55.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"98.75%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"act"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"pipeline"}
                    </span>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"2.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"5.12%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"30.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"53.76%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"41.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"74.34%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"20.4"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"36.55%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"matrix"}
                    </span>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"36.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"66.01%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"38.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"69.27%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"54.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"97.75%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"54.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"96.84%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"matrix"}
                    </span>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx" role="cell" data-sys="Lorx">
                    <b>
                      {"22.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"40.71%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell bt-win" role="cell" data-sys="act">
                    <b>
                      {"11.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"21.07%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"22.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"40.43%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"22.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"40.81%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"act"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"monorepo"}
                    </span>
                    <span className="bt-md bt-md-cold">
                      {"cold"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"20.3"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"36.22%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"22.2"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"39.64%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"32.0"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"57.21%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"32.9"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"58.81%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"monorepo"}
                    </span>
                    <span className="bt-md bt-md-warm">
                      {"warm"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"0.8"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"1.48%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"7.6"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"13.52%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"15.7"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"28.07%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"5.1"}
                      <small>
                        {"s"}
                      </small>
                    </b>
                    <i className="bt-bar" style={{"--w":"9.20%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
              </div>
              <div className="sl-grp sl-total" role="rowgroup" style={{"--g":"4"} as CSSProperties}>
                <div className="sl-cap">
                  <b>
                    {"Totals"}
                  </b>
                  <span>
                    {"all 24 tests"}
                  </span>
                  <em>
                    {"bar scale: 0–78 min"}
                  </em>
                </div>
                <div className="bt-slab" role="row">
                  <div className="bt-lbl" role="rowheader">
                    <span className="bt-wf">
                      {"sum of runs"}
                    </span>
                    <span className="bt-md">
                      {"compute cost"}
                    </span>
                  </div>
                  <div className="bt-cell bt-lx bt-win" role="cell" data-sys="Lorx">
                    <b>
                      {"50.5"}
                      <small>
                        {"min"}
                      </small>
                    </b>
                    <span className="bt-cost">
                      {"$0.124"}
                    </span>
                    <i className="bt-bar" style={{"--w":"64.64%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="act">
                    <b>
                      {"60.0"}
                      <small>
                        {"min"}
                      </small>
                    </b>
                    <span className="bt-cost">
                      {"$0.147"}
                    </span>
                    <i className="bt-bar" style={{"--w":"76.72%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="Forgejo Actions">
                    <b>
                      {"78.1"}
                      <small>
                        {"min"}
                      </small>
                    </b>
                    <span className="bt-cost">
                      {"$0.192"}
                    </span>
                    <i className="bt-bar" style={{"--w":"100.00%"} as CSSProperties} />
                  </div>
                  <div className="bt-cell" role="cell" data-sys="GitLab Runner">
                    <b>
                      {"71.4"}
                      <small>
                        {"min"}
                      </small>
                    </b>
                    <span className="bt-cost">
                      {"$0.176"}
                    </span>
                    <i className="bt-bar" style={{"--w":"91.41%"} as CSSProperties} />
                  </div>
                  <div className="bt-best" role="cell">
                    {"Lorx"}
                  </div>
                </div>
              </div>
            </div>
          </div>
          <div className="bx-legend">
            <span>
              <i className="k k-lx" />
              {"Lorx column"}
            </span>
            <span>
              <i className="k k-win" />
              {"lowest p50 in the row"}
            </span>
            <span>
              <i className="k k-bar" />
              {"bar length = seconds, shared scale within a project"}
            </span>
          </div>
        </details>
      </div>
      <div className="bx-in">
        <p className="bx-note">
          {"Pipeline runs the project's jobs in sequence. Matrix runs two parallel jobs on one toolchain. Monorepo has jobs with path filters; warm monorepo runs can skip jobs the commit did not touch, which is why those times drop below a second. Totals are the sum of successful measured runs across all 24 tests; cost is compute only, at the VM's hourly rate."}
        </p>
      </div>
    </section>
    <section className="bx-method">
      <div className="bx-in">
        <p className="bx-crumb">
          {"Method"}
        </p>
        <h2>
          {"How it was "}
          <em>
            {"measured."}
          </em>
        </h2>
        <ol className="bx-steps">
          <li>
            <b>
              {"01"}
            </b>
            <span>
              {"One Google Cloud e2-standard-4 VM: 4 vCPU, 16 GB RAM, 80 GB pd-standard disk, no swap."}
            </span>
          </li>
          <li>
            <b>
              {"02"}
            </b>
            <span>
              {"Systems ran one after another on the same machine. 24 tests each: 4 projects × pipeline, matrix, monorepo × cold and warm."}
            </span>
          </li>
          <li>
            <b>
              {"03"}
            </b>
            <span>
              {"Cold runs started with empty caches. Warm runs applied a small commit and ran again."}
            </span>
          </li>
          <li>
            <b>
              {"04"}
            </b>
            <span>
              {"3 measured runs per test. p50 is the middle value."}
            </span>
          </li>
        </ol>
      </div>
    </section>
    </main>
  );
}
