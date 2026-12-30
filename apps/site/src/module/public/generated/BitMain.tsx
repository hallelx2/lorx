import type { CSSProperties } from "react";
import { docsUrl } from "@/module/public/hosts.server";
/* Generated from the approved mockup bit.html. Shared chrome lives in PublicChrome. */
export const bodyClass = "v7";

export async function BitMain() {
  return (
    <main id="main">
    <section className="stage">
      <div className="stage-in">
        <div className="r">
          <div className="pnl L">
            <span className="tab">
              <i />
              {"bit CLI"}
            </span>
            <h1>
              {"Git, with "}
              <em>
                {"Lorx"}
              </em>
              {" built in."}
            </h1>
            <p className="dek">
              {"bit is a superset of git. Any command it doesn't recognise goes straight to git, and it adds what only a forge can offer: change requests, repository creation, importing from GitHub, and running workflows locally."}
            </p>
            <div className="hero-actions">
              <a className="btn " href="#install-bit">
                <span className="btn-face">
                  {"Install"}
                </span>
              </a>
              <a className="btn btn-ghost" href={await docsUrl("bit/reference")}>
                <span className="btn-face">
                  {"Command reference"}
                </span>
              </a>
            </div>
            <div className="pfoot">
              <span className="rule" />
              {"bit 0.1.7"}
            </div>
          </div>
        </div>
        <div className="r">
          <figure className="art al">
            <span className="cnr a" />
            <span className="cnr b" />
            <span className="cnr c" />
            <span className="cnr d" />
            <figcaption className="cap">
              {"Fig. 01 · a thin layer on git"}
            </figcaption>
            <svg viewBox="0 0 640 600" className="ill" role="img" aria-label="bit drawn as a thin plate on top of git. Commands bit does not recognise pass straight through to git; bit adds change requests, repository creation, import from GitHub and local runs.">
              <defs>
                <pattern id="hxbh" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                </pattern>
                <pattern id="hgbh" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                </pattern>
                <marker id="arbh" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arw" />
                </marker>
                <marker id="agbh" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                </marker>
              </defs>
              <path d="M320.0 228.0 L77.5 368.0" className="grid" />
              <path d="M354.6 248.0 L112.2 388.0" className="grid" />
              <path d="M389.3 268.0 L146.8 408.0" className="grid" />
              <path d="M423.9 288.0 L181.4 428.0" className="grid" />
              <path d="M458.6 308.0 L216.1 448.0" className="grid" />
              <path d="M493.2 328.0 L250.7 468.0" className="grid" />
              <path d="M527.8 348.0 L285.4 488.0" className="grid" />
              <path d="M562.5 368.0 L320.0 508.0" className="grid" />
              <path d="M320.0 228.0 L562.5 368.0" className="grid" />
              <path d="M285.4 248.0 L527.8 388.0" className="grid" />
              <path d="M250.7 268.0 L493.2 408.0" className="grid" />
              <path d="M216.1 288.0 L458.6 428.0" className="grid" />
              <path d="M181.4 308.0 L423.9 448.0" className="grid" />
              <path d="M146.8 328.0 L389.3 468.0" className="grid" />
              <path d="M112.2 348.0 L354.6 488.0" className="grid" />
              <path d="M77.5 368.0 L320.0 508.0" className="grid" />
              <polygon points="77.5,390.0 320.0,530.0 320.0,508.0 77.5,368.0" className="face" fill="url(#hxbh)" />
              <polygon points="562.5,390.0 320.0,530.0 320.0,508.0 562.5,368.0" className="side" />
              <polygon points="320.0,228.0 562.5,368.0 320.0,508.0 77.5,368.0" className="top" />
              <path d="M320.0 248.0 L320.0 178.0" className="dot" />
              <path d="M527.8 368.0 L527.8 298.0" className="dot" />
              <path d="M112.2 368.0 L112.2 298.0" className="dot" />
              <path d="M320.0 488.0 L320.0 418.0" className="dot" />
              <polygon points="112.2,298.0 320.0,418.0 320.0,406.0 112.2,286.0" className="face" fill="url(#hxbh)" />
              <polygon points="527.8,298.0 320.0,418.0 320.0,406.0 527.8,286.0" className="side" />
              <polygon points="320.0,166.0 527.8,286.0 320.0,406.0 112.2,286.0" className="top" />
              <polygon points="242.1,231.0 320.0,276.0 320.0,250.0 242.1,205.0" className="face" fill="url(#hxbh)" />
              <polygon points="397.9,231.0 320.0,276.0 320.0,250.0 397.9,205.0" className="side" />
              <polygon points="320.0,160.0 397.9,205.0 320.0,250.0 242.1,205.0" className="top" />
              <polygon points="337.3,286.0 415.3,331.0 415.3,305.0 337.3,260.0" className="face" fill="url(#hxbh)" />
              <polygon points="493.2,286.0 415.3,331.0 415.3,305.0 493.2,260.0" className="side" />
              <polygon points="415.3,215.0 493.2,260.0 415.3,305.0 337.3,260.0" className="top" />
              <polygon points="146.8,286.0 224.7,331.0 224.7,305.0 146.8,260.0" className="face" fill="url(#hxbh)" />
              <polygon points="302.7,286.0 224.7,331.0 224.7,305.0 302.7,260.0" className="side" />
              <polygon points="224.7,215.0 302.7,260.0 224.7,305.0 146.8,260.0" className="top" />
              <polygon points="242.1,341.0 320.0,386.0 320.0,360.0 242.1,315.0" className="gface" fill="url(#hgbh)" />
              <polygon points="397.9,341.0 320.0,386.0 320.0,360.0 397.9,315.0" className="gside" />
              <polygon points="320.0,270.0 397.9,315.0 320.0,360.0 242.1,315.0" className="gtop" />
              <path d="M60.2 235.0 V380.0" className="dash" markerEnd="url(#arbh)" />
              <path d="M320.0 205.0 L320.0 151.0" className="lead" />
              <circle cx="320.0" cy="205.0" r="2.6" className="ldot" />
              <path d="M415.3 260.0 L415.3 230.0 L505.3 230.0" className="lead" />
              <circle cx="415.3" cy="260.0" r="2.6" className="ldot" />
              <path d="M320.0 315.0 L320.0 365.0 L390.0 365.0" className="lead" />
              <circle cx="320.0" cy="315.0" r="2.6" className="ldot" />
              <path d="M224.7 260.0 L224.7 456.0 L184.7 456.0" className="lead" />
              <circle cx="224.7" cy="260.0" r="2.6" className="ldot" />
              <path d="M432.6 454.0 L432.6 494.0 L462.6 494.0" className="lead" />
              <circle cx="432.6" cy="454.0" r="2.6" className="ldot" />
              <g className="chip">
                <rect x="12.0" y="193.0" width="187" height="40" rx="3" />
                <text x="23.0" y="210.0" className="t">
                  {"unrecognised command"}
                </text>
                <text x="23.0" y="225.0" className="s">
                  {"goes straight to git"}
                </text>
              </g>
              <g className="chip">
                <rect x="251.5" y="111.0" width="137" height="40" rx="3" />
                <text x="262.5" y="128.0" className="t">
                  {"bit cr"}
                </text>
                <text x="262.5" y="143.0" className="s">
                  {"change requests"}
                </text>
              </g>
              <g className="chip">
                <rect x="505.3" y="217.0" width="146" height="26" rx="3" />
                <text x="516.3" y="234.5" className="t">
                  {"bit repo create"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="390.0" y="345.0" width="152" height="40" rx="3" />
                <text x="401.0" y="362.0" className="t">
                  {"bit run"}
                </text>
                <text x="401.0" y="377.0" className="s">
                  {"workflows locally"}
                </text>
              </g>
              <g className="chip">
                <rect x="103.7" y="443.0" width="162" height="26" rx="3" />
                <text x="114.7" y="460.5" className="t">
                  {"bit import github"}
                </text>
              </g>
              <g className="chip">
                <rect x="462.6" y="474.0" width="152" height="40" rx="3" />
                <text x="473.6" y="491.0" className="t">
                  {"git 2.x"}
                </text>
                <text x="473.6" y="506.0" className="s">
                  {"every git command"}
                </text>
              </g>
            </svg>
          </figure>
          <aside className="sidecar s-r light">
            <p className="k">
              {"Passthrough"}
            </p>
            <h3>
              {"Still git."}
            </h3>
            <p>
              {"Any command bit doesn't recognise goes straight to git. bit needs git 2.x."}
            </p>
          </aside>
        </div>
        <div className="r">
          <div className="pnl R">
            <span className="tab">
              <i />
              {"Install"}
            </span>
            <h2 id="install-bit">
              {"One command. "}
              <em>
                {"No root."}
              </em>
            </h2>
            <p className="lead">
              {"The installer downloads the build for your platform, checks it against the release's SHA256SUMS, and installs it for your user only. bit needs git 2.x."}
            </p>
            <div>
              <div className="code">
                <div className="code-top">
                  <span>
                    {"Linux and macOS"}
                  </span>
                  <button type="button" className="copy" data-copy="#bit-inst">
                    {"Copy"}
                  </button>
                </div>
                <pre id="bit-inst">
                  {"curl -fsSL https://bit.lorx.space/install.sh | sh"}
                </pre>
              </div>
              <div className="code">
                <div className="code-top">
                  <span>
                    {"Windows (PowerShell)"}
                  </span>
                  <button type="button" className="copy" data-copy="#bit-ps">
                    {"Copy"}
                  </button>
                </div>
                <pre id="bit-ps">
                  {"irm https://bit.lorx.space/install.ps1 | iex"}
                </pre>
              </div>
            </div>
          </div>
        </div>
        <div className="r">
          <figure className="art ar">
            <span className="cnr a" />
            <span className="cnr b" />
            <span className="cnr c" />
            <span className="cnr d" />
            <figcaption className="cap">
              {"Fig. 02 · download, check, install"}
            </figcaption>
            <svg viewBox="0 0 640 400" className="ill" role="img" aria-label="Installer: download the build for your platform, check it against SHA256SUMS, install to your user's bin directory.">
              <defs>
                <pattern id="hxbi" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                </pattern>
                <pattern id="hgbi" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                </pattern>
                <marker id="arbi" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arw" />
                </marker>
                <marker id="agbi" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                </marker>
              </defs>
              <path d="M120.0 200.0 L431.8 380.0" className="bright" />
              <path d="M120.0 200.0 L431.8 380.0" className="flow" />
              <polygon points="16.1,200.0 120.0,260.0 120.0,190.0 16.1,130.0" className="face" fill="url(#hxbi)" />
              <polygon points="223.9,200.0 120.0,260.0 120.0,190.0 223.9,130.0" className="side" />
              <polygon points="120.0,70.0 223.9,130.0 120.0,190.0 16.1,130.0" className="top" />
              <path d="M68.0 100.0 L172.0 160.0" className="solid" />
              <path d="M172.0 100.0 L68.0 160.0" className="faint" />
              <polygon points="206.6,290.0 275.9,330.0 275.9,316.0 206.6,276.0" className="face" fill="url(#hxbi)" />
              <polygon points="345.2,290.0 275.9,330.0 275.9,316.0 345.2,276.0" className="side" />
              <polygon points="275.9,236.0 345.2,276.0 275.9,316.0 206.6,276.0" className="ctop" />
              <polygon points="275.9,236.0 345.2,276.0 275.9,316.0 206.6,276.0" className="hatchonly" fill="url(#hxbi)" />
              <polygon points="227.4,276.0 275.9,304.0 275.9,294.0 227.4,266.0" className="gface" fill="url(#hgbi)" />
              <polygon points="324.4,276.0 275.9,304.0 275.9,294.0 324.4,266.0" className="gside" />
              <polygon points="275.9,238.0 324.4,266.0 275.9,294.0 227.4,266.0" className="gtop" />
              <polygon points="327.8,380.0 431.8,440.0 431.8,410.0 327.8,350.0" className="face" fill="url(#hxbi)" />
              <polygon points="535.7,380.0 431.8,440.0 431.8,410.0 535.7,350.0" className="side" />
              <polygon points="431.8,290.0 535.7,350.0 431.8,410.0 327.8,350.0" className="top" />
              <polygon points="379.8,332.0 462.9,380.0 462.9,372.0 379.8,324.0" className="face" fill="url(#hxbi)" />
              <polygon points="514.9,350.0 462.9,380.0 462.9,372.0 514.9,342.0" className="side" />
              <polygon points="431.8,294.0 514.9,342.0 462.9,372.0 379.8,324.0" className="top" />
              <path d="M120.0 130.0 L120.0 90.0" className="lead" />
              <circle cx="120.0" cy="130.0" r="2.6" className="ldot" />
              <path d="M275.9 266.0 L275.9 216.0" className="lead" />
              <circle cx="275.9" cy="266.0" r="2.6" className="ldot" />
              <path d="M431.8 342.0 L441.8 342.0 L441.8 432.0" className="lead" />
              <circle cx="431.8" cy="342.0" r="2.6" className="ldot" />
              <g className="chip">
                <rect x="44.0" y="50.0" width="152" height="40" rx="3" />
                <text x="55.0" y="67.0" className="t">
                  {"build"}
                </text>
                <text x="55.0" y="82.0" className="s">
                  {"for your platform"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="223.9" y="176.0" width="104" height="40" rx="3" />
                <text x="234.9" y="193.0" className="t">
                  {"SHA256SUMS"}
                </text>
                <text x="234.9" y="208.0" className="s">
                  {"checked"}
                </text>
              </g>
              <g className="chip">
                <rect x="342.8" y="432.0" width="198" height="40" rx="3" />
                <text x="353.8" y="449.0" className="t">
                  {"~/.local/bin"}
                </text>
                <text x="353.8" y="464.0" className="s">
                  {"your user only, no root"}
                </text>
              </g>
            </svg>
          </figure>
          <aside className="sidecar s-l">
            <p className="k">
              {"Platforms"}
            </p>
            <p>
              {"Linux and macOS on x86_64 and arm64, Windows on x64 and arm64."}
            </p>
            <p>
              <code>
                {"BIT_INSTALL_DIR"}
              </code>
              {" defaults to "}
              <code>
                {"~/.local/bin"}
              </code>
              {"; "}
              <code>
                {"BIT_VERSION"}
              </code>
              {" defaults to the latest release."}
            </p>
          </aside>
        </div>
        <div className="r">
          <div className="pnl L">
            <span className="tab">
              <i />
              {"Daily use"}
            </span>
            <h2>
              {"The plan, "}
              <em>
                {"before you push."}
              </em>
            </h2>
            <div className="code">
              <div className="code-top">
                <span>
                  {"terminal"}
                </span>
              </div>
              <pre>
                <span className="g">
                  {"$"}
                </span>
                {" bit run --list       "}
                <span className="c">
                  {"# the plan, and what would be skipped"}
                </span>
                {"\n"}
                <span className="g">
                  {"$"}
                </span>
                {" bit run              "}
                <span className="c">
                  {"# jobs whose paths changed"}
                </span>
                {"\n"}
                <span className="g">
                  {"$"}
                </span>
                {" bit run --all        "}
                <span className="c">
                  {"# every push job"}
                </span>
                {"\n"}
                <span className="g">
                  {"$"}
                </span>
                {" bit review           "}
                <span className="c">
                  {"# breaking changes to public APIs, routes, migrations"}
                </span>
              </pre>
            </div>
            <ol className="nrows two" style={{"marginTop":"22px"} as CSSProperties}>
              <li>
                <span>
                  <b>
                    {"Same planner as the server"}
                  </b>
                  <code>
                    {"bit run"}
                  </code>
                  {" uses the planner and runner the server uses, so what passes locally is what passes after you push."}
                </span>
              </li>
              <li>
                <span>
                  <b>
                    {"Skips what passed"}
                  </b>
                  {"Steps that passed before with the same inputs are skipped. "}
                  <code>
                    {"--no-cache"}
                  </code>
                  {" runs every step anyway."}
                </span>
              </li>
              <li>
                <span>
                  <b>
                    {"Catch breaks early"}
                  </b>
                  <code>
                    {"bit review"}
                  </code>
                  {" flags breaking changes to public APIs, routes and migrations."}
                </span>
              </li>
            </ol>
          </div>
        </div>
        <div className="r">
          <figure className="art al">
            <span className="cnr a" />
            <span className="cnr b" />
            <span className="cnr c" />
            <span className="cnr d" />
            <figcaption className="cap">
              {"Fig. 03 · one planner, two places"}
            </figcaption>
            <svg viewBox="0 0 640 520" className="ill" role="img" aria-label="Your laptop and the server share one planner. bit run --list shows the plan: changed jobs run, steps that passed are skipped.">
              <defs>
                <pattern id="hxbd" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                </pattern>
                <pattern id="hgbd" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                </pattern>
                <marker id="arbd" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arw" />
                </marker>
                <marker id="agbd" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                </marker>
              </defs>
              <path d="M291.2 270.0 L429.8 350.0" className="dash" />
              <polygon points="40.1,225.0 204.6,320.0 204.6,312.0 40.1,217.0" className="face" fill="url(#hxbd)" />
              <polygon points="334.5,245.0 204.6,320.0 204.6,312.0 334.5,237.0" className="side" />
              <polygon points="170.0,142.0 334.5,237.0 204.6,312.0 40.1,217.0" className="top" />
              <polygon points="40.1,217.0 47.0,221.0 47.0,121.0 40.1,117.0" className="face" fill="url(#hxbd)" />
              <polygon points="176.9,146.0 47.0,221.0 47.0,121.0 176.9,46.0" className="side" />
              <polygon points="170.0,42.0 176.9,46.0 47.0,121.0 40.1,117.0" className="top" />
              <polygon points="170.9,191.5 266.1,246.5 266.1,236.5 170.9,181.5" className="gface" fill="url(#hgbd)" />
              <polygon points="295.6,229.5 266.1,246.5 266.1,236.5 295.6,219.5" className="gside" />
              <polygon points="200.3,164.5 295.6,219.5 266.1,236.5 170.9,181.5" className="gtop" />
              <polygon points="132.8,213.5 228.0,268.5 228.0,258.5 132.8,203.5" className="face" fill="url(#hxbd)" />
              <polygon points="257.5,251.5 228.0,268.5 228.0,258.5 257.5,241.5" className="side" />
              <polygon points="162.2,186.5 257.5,241.5 228.0,258.5 132.8,203.5" className="ctop" />
              <polygon points="162.2,186.5 257.5,241.5 228.0,258.5 132.8,203.5" className="hatchonly" fill="url(#hxbd)" />
              <polygon points="94.7,235.5 189.9,290.5 189.9,280.5 94.7,225.5" className="face" fill="url(#hxbd)" />
              <polygon points="219.4,273.5 189.9,290.5 189.9,280.5 219.4,263.5" className="side" />
              <polygon points="124.1,208.5 219.4,263.5 189.9,280.5 94.7,225.5" className="ctop" />
              <polygon points="124.1,208.5 219.4,263.5 189.9,280.5 94.7,225.5" className="hatchonly" fill="url(#hxbd)" />
              <polygon points="386.5,375.0 481.8,430.0 481.8,340.0 386.5,285.0" className="face" fill="url(#hxbd)" />
              <polygon points="577.0,375.0 481.8,430.0 481.8,340.0 577.0,285.0" className="side" />
              <polygon points="481.8,230.0 577.0,285.0 481.8,340.0 386.5,285.0" className="top" />
              <path d="M481.8 248.0 L545.9 285.0" className="faint" />
              <path d="M460.4 260.3 L505.3 286.2" className="faint" />
              <path d="M439.0 272.7 L503.1 309.7" className="faint" />
              <path d="M417.7 285.0 L462.5 310.9" className="faint" />
              <path d="M112.8 117.0 L112.8 40" className="lead" />
              <circle cx="112.8" cy="117.0" r="2.6" className="ldot" />
              <path d="M195.1 222.5 L195.1 380 L110 380" className="lead" />
              <circle cx="195.1" cy="222.5" r="2.6" className="ldot" />
              <path d="M481.8 285.0 L471.8 235.0" className="lead" />
              <circle cx="481.8" cy="285.0" r="2.6" className="ldot" />
              <path d="M360.5 310.0 L400.5 310.0 L400.5 470" className="lead" />
              <circle cx="360.5" cy="310.0" r="2.6" className="ldot" />
              <g className="chip chip-ink">
                <rect x="20.0" y="20.0" width="213" height="40" rx="3" />
                <text x="31.0" y="37.0" className="t">
                  {"bit run --list"}
                </text>
                <text x="31.0" y="52.0" className="s">
                  {"the plan, before you push"}
                </text>
              </g>
              <g className="chip chip-d">
                <rect x="40.0" y="360.0" width="162" height="40" rx="3" />
                <text x="51.0" y="377.0" className="t">
                  {"steps that passed"}
                </text>
                <text x="51.0" y="392.0" className="s">
                  {"skipped"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="372.8" y="195.0" width="198" height="40" rx="3" />
                <text x="383.8" y="212.0" className="t">
                  {"server"}
                </text>
                <text x="383.8" y="227.0" className="s">
                  {"same planner and runner"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="237.0" y="457.0" width="327" height="26" rx="3" />
                <text x="248.0" y="474.5" className="t">
                  {"what passes locally passes after push"}
                </text>
              </g>
            </svg>
          </figure>
          <aside className="sidecar s-r light">
            <p className="k">
              {"Skip"}
            </p>
            <h3>
              {"Skips what passed"}
            </h3>
            <p>
              {"Steps that passed before with the same inputs are skipped. "}
              <code>
                {"--no-cache"}
              </code>
              {" runs every step anyway."}
            </p>
          </aside>
        </div>
        <div className="r">
          <div className="pnl R">
            <span className="tab">
              <i />
              {"Commands"}
            </span>
            <h2>
              {"Beyond "}
              <em>
                {"git."}
              </em>
            </h2>
            <div className="code">
              <div className="code-top">
                <span>
                  {"terminal"}
                </span>
              </div>
              <pre>
                {"bit auth login https://git.lorx.space      "}
                <span className="c">
                  {"# approve this device in the browser"}
                </span>
                {"\nbit repo create my-project --push          "}
                <span className="c">
                  {"# create it on Lorx and push"}
                </span>
                {"\nbit clone owner/name\nbit cr create                              "}
                <span className="c">
                  {"# open a change request for the current branch"}
                </span>
                {"\nbit runs list                              "}
                <span className="c">
                  {"# CI runs on Lorx for this repository"}
                </span>
                {"\nbit import github owner/name               "}
                <span className="c">
                  {"# bring a GitHub repository's pull requests across"}
                </span>
              </pre>
            </div>
            <p className="note">
              <code>
                {"bit --help"}
              </code>
              {" lists everything, and "}
              <code>
                {"bit <command> --help"}
              </code>
              {" explains a command. bit 0.1.7."}
            </p>
          </div>
        </div>
        <div className="r">
          <figure className="art ar end">
            <span className="cnr a" />
            <span className="cnr b" />
            <span className="cnr c" />
            <span className="cnr d" />
            <figcaption className="cap">
              {"Fig. 04 · bit and git.lorx.space"}
            </figcaption>
            <svg viewBox="0 0 640 520" className="ill" role="img" aria-label="bit on your machine talking to git.lorx.space: auth login, repo create, change requests, runs and GitHub import.">
              <defs>
                <pattern id="hxbc" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                </pattern>
                <pattern id="hgbc" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                </pattern>
                <marker id="arbc" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arw" />
                </marker>
                <marker id="agbc" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                </marker>
              </defs>
              <path d="M253.9 216.0 L401.1 301.0" className="bright" />
              <path d="M227.9 231.0 L375.2 316.0" className="dash" />
              <path d="M202.0 246.0 L349.2 331.0" className="dash" />
              <polygon points="63.4,200.0 176.0,265.0 176.0,257.0 63.4,192.0" className="face" fill="url(#hxbc)" />
              <polygon points="262.6,215.0 176.0,265.0 176.0,257.0 262.6,207.0" className="side" />
              <polygon points="150.0,142.0 262.6,207.0 176.0,257.0 63.4,192.0" className="top" />
              <polygon points="63.4,192.0 70.3,196.0 70.3,116.0 63.4,112.0" className="inkface" />
              <polygon points="156.9,146.0 70.3,196.0 70.3,116.0 156.9,66.0" className="inkside" />
              <polygon points="150.0,62.0 156.9,66.0 70.3,116.0 63.4,112.0" className="inktop" />
              <polygon points="340.5,340.0 444.4,400.0 444.4,290.0 340.5,230.0" className="face" fill="url(#hxbc)" />
              <polygon points="548.4,340.0 444.4,400.0 444.4,290.0 548.4,230.0" className="side" />
              <polygon points="444.4,170.0 548.4,230.0 444.4,290.0 340.5,230.0" className="top" />
              <path d="M444.4 190.0 L513.7 230.0" className="faint" />
              <path d="M421.4 203.3 L469.9 231.3" className="faint" />
              <path d="M398.3 216.7 L467.5 256.7" className="faint" />
              <path d="M375.2 230.0 L423.7 258.0" className="faint" />
              <path d="M444.4 230.0 L444.4 183.0" className="lead" />
              <circle cx="444.4" cy="230.0" r="2.6" className="ldot" />
              <path d="M110.2 89.0 L110.2 36" className="lead" />
              <circle cx="110.2" cy="89.0" r="2.6" className="ldot" />
              <path d="M119.7 232.5 L119.7 466" className="lead" />
              <circle cx="119.7" cy="232.5" r="2.6" className="ldot" />
              <path d="M119.7 330 L170 330" className="lead" />
              <path d="M119.7 364 L170 364" className="lead" />
              <path d="M119.7 398 L170 398" className="lead" />
              <path d="M119.7 432 L170 432" className="lead" />
              <path d="M119.7 466 L170 466" className="lead" />
              <g className="chip chip-g">
                <rect x="375.4" y="157.0" width="138" height="26" rx="3" />
                <text x="386.4" y="174.5" className="t">
                  {"git.lorx.space"}
                </text>
              </g>
              <g className="chip chip-ink">
                <rect x="62.2" y="23.0" width="96" height="26" rx="3" />
                <text x="73.2" y="40.5" className="t">
                  {"bit 0.1.7"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="150.0" y="317.0" width="129" height="26" rx="3" />
                <text x="161.0" y="334.5" className="t">
                  {"bit auth login"}
                </text>
              </g>
              <g className="chip">
                <rect x="150.0" y="351.0" width="190" height="26" rx="3" />
                <text x="161.0" y="368.5" className="t">
                  {"bit repo create --push"}
                </text>
              </g>
              <g className="chip">
                <rect x="150.0" y="385.0" width="121" height="26" rx="3" />
                <text x="161.0" y="402.5" className="t">
                  {"bit cr create"}
                </text>
              </g>
              <g className="chip">
                <rect x="150.0" y="419.0" width="121" height="26" rx="3" />
                <text x="161.0" y="436.5" className="t">
                  {"bit runs list"}
                </text>
              </g>
              <g className="chip">
                <rect x="150.0" y="453.0" width="152" height="26" rx="3" />
                <text x="161.0" y="470.5" className="t">
                  {"bit import github"}
                </text>
              </g>
            </svg>
          </figure>
          <aside className="sidecar s-l light">
            <p className="k">
              {"Reference"}
            </p>
            <h3>
              {"Every command, every flag."}
            </h3>
            <div className="hero-actions">
              <a className="btn " href={await docsUrl("bit/reference")}>
                <span className="btn-face">
                  {"Full bit reference"}
                </span>
              </a>
            </div>
          </aside>
        </div>
      </div>
    </section>
    </main>
  );
}
