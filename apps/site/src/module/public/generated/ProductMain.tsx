import { docsUrl } from "@/module/public/hosts.server";
/* Generated from the approved mockup product.html. Shared chrome lives in PublicChrome. */
export const bodyClass = "v7";

export async function ProductMain() {
  return (
    <main id="main">
    <section className="stage">
      <div className="stage-in">
        <div className="r">
          <div className="pnl L">
            <span className="tab">
              <i />
              {"Product"}
            </span>
            <h1>
              {"A forge with CI "}
              <em>
                {"built in."}
              </em>
            </h1>
            <p className="dek">
              {"Lorx is a git-compatible code forge: git hosting, change requests, an actions engine and a review engine, in one Rust binary. Every repository is an ordinary git repository, served over smart HTTP and SSH."}
            </p>
            <div className="hero-actions">
              <a className="btn " href="/sign-up">
                <span className="btn-face">
                  {"Get started"}
                </span>
              </a>
              <div className="cmd">
                <code id="prod-cmd">
                  {"curl -fsSL https://bit.lorx.space/install.sh | sh"}
                </code>
                <button type="button" className="copy" data-copy="#prod-cmd">
                  {"Copy"}
                </button>
              </div>
            </div>
            <div className="pfoot">
              <span className="rule" />
              {"one Rust binary · open source"}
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
              {"Fig. 01 · one binary, four engines"}
            </figcaption>
            <svg viewBox="0 0 640 600" className="ill ill-stack" role="img" aria-label="One Rust binary drawn as four stacked plates: git hosting, change requests, an actions engine and a review engine, served over smart HTTP and SSH.">
              <defs>
                <pattern id="hxfs" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                </pattern>
                <pattern id="hgfs" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                </pattern>
                <marker id="arfs" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arw" />
                </marker>
                <marker id="agfs" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                </marker>
              </defs>
              <path d="M236.0 318.0 L236.0 50.0" className="dot" />
              <path d="M391.9 408.0 L391.9 140.0" className="dot" />
              <path d="M80.1 408.0 L80.1 140.0" className="dot" />
              <path d="M236.0 498.0 L236.0 230.0" className="dot" />
              <polygon points="80.1,408.0 236.0,498.0 236.0,482.0 80.1,392.0" className="face" fill="url(#hxfs)" />
              <polygon points="391.9,408.0 236.0,498.0 236.0,482.0 391.9,392.0" className="side" />
              <polygon points="236.0,302.0 391.9,392.0 236.0,482.0 80.1,392.0" className="top" />
              <path d="M230.8 335.0 L334.7 395.0" className="faint" />
              <path d="M201.4 352.0 L270.6 392.0" className="faint" />
              <path d="M171.9 369.0 L275.8 429.0" className="faint" />
              <path d="M142.5 386.0 L211.8 426.0" className="faint" />
              <path d="M253.3 352.0 L158.1 407.0" className="solid" />
              <path d="M218.7 372.0 L262.0 397.0 L201.4 432.0" className="solid" />
              <circle cx="158.1" cy="407.0" r="3" className="ldot" />
              <circle cx="201.4" cy="432.0" r="3" className="ldot" />
              <polygon points="80.1,324.0 236.0,414.0 236.0,398.0 80.1,308.0" className="face" fill="url(#hxfs)" />
              <polygon points="391.9,324.0 236.0,414.0 236.0,398.0 391.9,308.0" className="side" />
              <polygon points="236.0,218.0 391.9,308.0 236.0,398.0 80.1,308.0" className="top" />
              <polygon points="128.6,306.0 180.6,336.0 180.6,330.0 128.6,300.0" className="face" fill="url(#hxfs)" />
              <polygon points="284.5,276.0 180.6,336.0 180.6,330.0 284.5,270.0" className="side" />
              <polygon points="232.5,240.0 284.5,270.0 180.6,330.0 128.6,300.0" className="top" />
              <polygon points="191.0,342.0 242.9,372.0 242.9,366.0 191.0,336.0" className="face" fill="url(#hxfs)" />
              <polygon points="329.5,322.0 242.9,372.0 242.9,366.0 329.5,316.0" className="side" />
              <polygon points="277.6,286.0 329.5,316.0 242.9,366.0 191.0,336.0" className="ctop" />
              <polygon points="277.6,286.0 329.5,316.0 242.9,366.0 191.0,336.0" className="hatchonly" fill="url(#hxfs)" />
              <polygon points="80.1,240.0 236.0,330.0 236.0,314.0 80.1,224.0" className="gface" fill="url(#hgfs)" />
              <polygon points="391.9,240.0 236.0,330.0 236.0,314.0 391.9,224.0" className="gside" />
              <polygon points="236.0,134.0 391.9,224.0 236.0,314.0 80.1,224.0" className="gtop" />
              <polygon points="189.2,185.0 236.0,212.0 236.0,194.0 189.2,167.0" className="gface" fill="url(#hgfs)" />
              <polygon points="282.8,185.0 236.0,212.0 236.0,194.0 282.8,167.0" className="gside" />
              <polygon points="236.0,140.0 282.8,167.0 236.0,194.0 189.2,167.0" className="gtop" />
              <polygon points="123.4,223.0 170.2,250.0 170.2,232.0 123.4,205.0" className="gface" fill="url(#hgfs)" />
              <polygon points="216.9,223.0 170.2,250.0 170.2,232.0 216.9,205.0" className="gside" />
              <polygon points="170.2,178.0 216.9,205.0 170.2,232.0 123.4,205.0" className="gtop" />
              <polygon points="225.6,244.0 272.4,271.0 272.4,253.0 225.6,226.0" className="face" fill="url(#hxfs)" />
              <polygon points="319.1,244.0 272.4,271.0 272.4,253.0 319.1,226.0" className="side" />
              <polygon points="272.4,199.0 319.1,226.0 272.4,253.0 225.6,226.0" className="top" />
              <path d="M259.4 198.5 L249.0 230.5" className="bright" />
              <path d="M193.6 236.5 L239.5 236.0" className="bright" />
              <polygon points="80.1,156.0 236.0,246.0 236.0,230.0 80.1,140.0" className="face" fill="url(#hxfs)" />
              <polygon points="391.9,156.0 236.0,246.0 236.0,230.0 391.9,140.0" className="side" />
              <polygon points="236.0,50.0 391.9,140.0 236.0,230.0 80.1,140.0" className="top" />
              <polygon points="139.0,140.0 236.0,196.0 236.0,191.0 139.0,135.0" className="face" fill="url(#hxfs)" />
              <polygon points="333.0,140.0 236.0,196.0 236.0,191.0 333.0,135.0" className="side" />
              <polygon points="236.0,79.0 333.0,135.0 236.0,191.0 139.0,135.0" className="top" />
              <path d="M236.0 97.0 L301.8 135.0" className="faint" />
              <path d="M214.1 109.7 L260.1 136.3" className="faint" />
              <path d="M192.1 122.3 L257.9 160.3" className="faint" />
              <path d="M170.2 135.0 L216.3 161.6" className="faint" />
              <polygon points="216.9,164.0 236.0,175.0 236.0,165.0 216.9,154.0" className="gface" fill="url(#hgfs)" />
              <polygon points="255.1,164.0 236.0,175.0 236.0,165.0 255.1,154.0" className="gside" />
              <polygon points="236.0,143.0 255.1,154.0 236.0,165.0 216.9,154.0" className="gtop" />
              <path d="M391.9 400.0 L440 400.0" className="lead" />
              <circle cx="391.9" cy="400.0" r="2.6" className="ldot" />
              <path d="M391.9 316.0 L440 316.0" className="lead" />
              <circle cx="391.9" cy="316.0" r="2.6" className="ldot" />
              <path d="M391.9 232.0 L440 232.0" className="lead" />
              <circle cx="391.9" cy="232.0" r="2.6" className="ldot" />
              <path d="M391.9 148.0 L440 148.0" className="lead" />
              <circle cx="391.9" cy="148.0" r="2.6" className="ldot" />
              <path d="M236.0 50.0 L236.0 25.0" className="lead" />
              <circle cx="236.0" cy="50.0" r="2.6" className="ldot" />
              <path d="M80.1 400.0 L80.1 507.0" className="lead" />
              <circle cx="80.1" cy="400.0" r="2.6" className="ldot" />
              <g className="chip">
                <rect x="440.0" y="380.0" width="160" height="40" rx="3" />
                <text x="451.0" y="397.0" className="t">
                  {"git hosting"}
                </text>
                <text x="451.0" y="412.0" className="s">
                  {"ordinary git repos"}
                </text>
              </g>
              <g className="chip">
                <rect x="440.0" y="296.0" width="146" height="40" rx="3" />
                <text x="451.0" y="313.0" className="t">
                  {"change requests"}
                </text>
                <text x="451.0" y="328.0" className="s">
                  {"review, merge"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="440.0" y="212.0" width="138" height="40" rx="3" />
                <text x="451.0" y="229.0" className="t">
                  {"actions engine"}
                </text>
                <text x="451.0" y="244.0" className="s">
                  {".lorx/actions"}
                </text>
              </g>
              <g className="chip">
                <rect x="440.0" y="128.0" width="144" height="40" rx="3" />
                <text x="451.0" y="145.0" className="t">
                  {"review engine"}
                </text>
                <text x="451.0" y="160.0" className="s">
                  {"breaking changes"}
                </text>
              </g>
              <g className="chip chip-ink">
                <rect x="163.0" y="-1.0" width="146" height="26" rx="3" />
                <text x="174.0" y="16.5" className="t">
                  {"one Rust binary"}
                </text>
              </g>
              <g className="chip">
                <rect x="20.0" y="507.0" width="170" height="26" rx="3" />
                <text x="31.0" y="524.5" className="t">
                  {"smart HTTP and SSH"}
                </text>
              </g>
            </svg>
          </figure>
          <aside className="sidecar s-r light">
            <p className="k">
              {"Git"}
            </p>
            <h3>
              {"Real git repositories"}
            </h3>
            <p>
              {"Clone, push and pull with any git client over HTTPS or SSH. Take your code anywhere."}
            </p>
          </aside>
        </div>
        <div className="r">
          <div className="pnl R">
            <span className="tab">
              <i />
              {"Continuous integration"}
            </span>
            <h2>
              {"Every push runs "}
              <em>
                {"the same loop."}
              </em>
            </h2>
            <p className="lead">
              {"Release and deploy are steps you write in your workflow. Lorx plans and runs them with the rest of the graph."}
            </p>
            <div className="pfoot">
              <span className="rule" />
              {"Hosted runs on Lorx are coming soon."}
            </div>
          </div>
        </div>
        <div className="r">
          <figure className="art aw">
            <span className="cnr a" />
            <span className="cnr b" />
            <span className="cnr c" />
            <span className="cnr d" />
            <figcaption className="cap">
              {"Fig. 02 · commit to deploy, and round again"}
            </figcaption>
            <svg viewBox="0 0 1200 680" className="ill ill-loop" role="img" aria-label="Continuous loop: commit, build, test, release and deploy on one track. A shared step runs once, a step that passed before is skipped, a job whose paths did not change does not run, and the next push starts the loop again.">
              <defs>
                <pattern id="hxlp" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                </pattern>
                <pattern id="hglp" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                </pattern>
                <marker id="arlp" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arw" />
                </marker>
                <marker id="aglp" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                </marker>
              </defs>
              <polygon points="147.6,351.0 771.1,711.0 771.1,695.0 147.6,335.0" className="face" fill="url(#hxlp)" />
              <polygon points="1143.5,496.0 771.1,711.0 771.1,695.0 1143.5,480.0" className="side" />
              <polygon points="520.0,120.0 1143.5,480.0 771.1,695.0 147.6,335.0" className="top" />
              <path d="M520.0 120.0 L147.6 335.0" className="grid" />
              <path d="M572.0 150.0 L199.6 365.0" className="grid" />
              <path d="M623.9 180.0 L251.5 395.0" className="grid" />
              <path d="M675.9 210.0 L303.5 425.0" className="grid" />
              <path d="M727.8 240.0 L355.5 455.0" className="grid" />
              <path d="M779.8 270.0 L407.4 485.0" className="grid" />
              <path d="M831.8 300.0 L459.4 515.0" className="grid" />
              <path d="M883.7 330.0 L511.3 545.0" className="grid" />
              <path d="M935.7 360.0 L563.3 575.0" className="grid" />
              <path d="M987.7 390.0 L615.3 605.0" className="grid" />
              <path d="M1039.6 420.0 L667.2 635.0" className="grid" />
              <path d="M1091.6 450.0 L719.2 665.0" className="grid" />
              <path d="M1143.5 480.0 L771.1 695.0" className="grid" />
              <path d="M520.0 120.0 L1143.5 480.0" className="grid" />
              <path d="M468.0 150.0 L1091.6 510.0" className="grid" />
              <path d="M416.1 180.0 L1039.6 540.0" className="grid" />
              <path d="M364.1 210.0 L987.7 570.0" className="grid" />
              <path d="M312.2 240.0 L935.7 600.0" className="grid" />
              <path d="M260.2 270.0 L883.7 630.0" className="grid" />
              <path d="M208.2 300.0 L831.8 660.0" className="grid" />
              <path d="M156.3 330.0 L779.8 690.0" className="grid" />
              <path d="M520.0 148.0 L1095.0 480.0 L771.1 667.0 L196.1 335.0 L520.0 148.0" className="dot" />
              <path d="M520.0 192.0 L1018.8 480.0 L771.1 623.0 L272.3 335.0 L520.0 192.0" className="dot" />
              <path d="M381.4 420.0 L234.2 335.0 L377.1 252.5 L520.0 170.0 L736.5 295.0 L927.0 405.0 L1056.9 480.0 L892.4 575.0" className="bright" />
              <path d="M381.4 420.0 L234.2 335.0 L377.1 252.5 L520.0 170.0 L736.5 295.0 L927.0 405.0 L1056.9 480.0 L892.4 575.0" className="flow" />
              <path d="M892.4 575.0 L771.1 645.0 L421.3 443.0" className="dash" markerEnd="url(#arlp)" />
              <path d="M333.8 277.5 L437.7 337.5" className="bright" />
              <path d="M437.7 337.5 L550.3 402.5 L736.5 295.0" className="dash" />
              <path d="M736.5 295.0 L641.2 350.0 L684.5 375.0" className="dot" />
              <path d="M927.0 405.0 L762.5 500.0" className="dot" />
              <path d="M932.2 598.0 L1013.6 645.0" className="dash" />
              <polygon points="297.4,252.5 377.1,298.5 377.1,244.5 297.4,198.5" className="gface" fill="url(#hglp)" />
              <polygon points="456.8,252.5 377.1,298.5 377.1,244.5 456.8,198.5" className="gside" />
              <polygon points="377.1,152.5 456.8,198.5 377.1,244.5 297.4,198.5" className="gtop" />
              <polygon points="656.8,295.0 736.5,341.0 736.5,287.0 656.8,241.0" className="gface" fill="url(#hglp)" />
              <polygon points="816.2,295.0 736.5,341.0 736.5,287.0 816.2,241.0" className="gside" />
              <polygon points="736.5,195.0 816.2,241.0 736.5,287.0 656.8,241.0" className="gtop" />
              <polygon points="385.8,337.5 437.7,367.5 437.7,357.5 385.8,327.5" className="gface" fill="url(#hglp)" />
              <polygon points="489.7,337.5 437.7,367.5 437.7,357.5 489.7,327.5" className="gside" />
              <polygon points="437.7,297.5 489.7,327.5 437.7,357.5 385.8,327.5" className="gtop" />
              <polygon points="385.8,321.5 437.7,351.5 437.7,341.5 385.8,311.5" className="gface" fill="url(#hglp)" />
              <polygon points="489.7,321.5 437.7,351.5 437.7,341.5 489.7,311.5" className="gside" />
              <polygon points="437.7,281.5 489.7,311.5 437.7,341.5 385.8,311.5" className="gtop" />
              <polygon points="636.0,375.0 684.5,403.0 684.5,377.0 636.0,349.0" className="face" fill="url(#hxlp)" />
              <polygon points="733.0,375.0 684.5,403.0 684.5,377.0 733.0,349.0" className="side" />
              <polygon points="684.5,321.0 733.0,349.0 684.5,377.0 636.0,349.0" className="ctop" />
              <polygon points="684.5,321.0 733.0,349.0 684.5,377.0 636.0,349.0" className="hatchonly" fill="url(#hxlp)" />
              <polygon points="847.4,405.0 927.0,451.0 927.0,397.0 847.4,351.0" className="face" fill="url(#hxlp)" />
              <polygon points="1006.7,405.0 927.0,451.0 927.0,397.0 1006.7,351.0" className="side" />
              <polygon points="927.0,305.0 1006.7,351.0 927.0,397.0 847.4,351.0" className="top" />
              <polygon points="301.8,420.0 381.4,466.0 381.4,412.0 301.8,366.0" className="face" fill="url(#hxlp)" />
              <polygon points="461.1,420.0 381.4,466.0 381.4,412.0 461.1,366.0" className="side" />
              <polygon points="381.4,320.0 461.1,366.0 381.4,412.0 301.8,366.0" className="top" />
              <polygon points="762.5,446.0 811.0,474.0 762.5,502.0 714.0,474.0" className="dot gfill" />
              <polygon points="714.0,500.0 762.5,528.0 762.5,502.0 714.0,474.0" className="dot gfill" />
              <polygon points="811.0,500.0 762.5,528.0 762.5,502.0 811.0,474.0" className="dot gfill" />
              <polygon points="812.7,575.0 892.4,621.0 892.4,567.0 812.7,521.0" className="face" fill="url(#hxlp)" />
              <polygon points="972.1,575.0 892.4,621.0 892.4,567.0 972.1,521.0" className="side" />
              <polygon points="892.4,475.0 972.1,521.0 892.4,567.0 812.7,521.0" className="top" />
              <polygon points="970.3,670.0 1031.0,705.0 1031.0,690.0 970.3,655.0" className="face" fill="url(#hxlp)" />
              <polygon points="1108.9,660.0 1031.0,705.0 1031.0,690.0 1108.9,645.0" className="side" />
              <polygon points="1048.3,610.0 1108.9,645.0 1031.0,690.0 970.3,655.0" className="top" />
              <polygon points="970.3,648.0 1031.0,683.0 1031.0,668.0 970.3,633.0" className="face" fill="url(#hxlp)" />
              <polygon points="1108.9,638.0 1031.0,683.0 1031.0,668.0 1108.9,623.0" className="side" />
              <polygon points="1048.3,588.0 1108.9,623.0 1031.0,668.0 970.3,633.0" className="top" />
              <polygon points="970.3,626.0 1031.0,661.0 1031.0,646.0 970.3,611.0" className="face" fill="url(#hxlp)" />
              <polygon points="1108.9,616.0 1031.0,661.0 1031.0,646.0 1108.9,601.0" className="side" />
              <polygon points="1048.3,566.0 1108.9,601.0 1031.0,646.0 970.3,611.0" className="top" />
              <polygon points="520.0,170.0 520.0,170.0 520.0,170.0 520.0,170.0" className="face" fill="url(#hxlp)" />
              <polygon points="520.0,170.0 520.0,170.0 520.0,170.0 520.0,170.0" className="side" />
              <polygon points="520.0,170.0 520.0,170.0 520.0,170.0 520.0,170.0" className="top" />
              <path d="M381.4 366.0 L381.4 436.0 L231.39999999999998 436.0" className="lead" />
              <circle cx="381.4" cy="366.0" r="2.6" className="ldot" />
              <path d="M377.1 198.5 L377.1 158.5 L227.10000000000002 158.5" className="lead" />
              <circle cx="377.1" cy="198.5" r="2.6" className="ldot" />
              <path d="M736.5 241.0 L736.5 181.0" className="lead" />
              <circle cx="736.5" cy="241.0" r="2.6" className="ldot" />
              <path d="M927.0 351.0 L927.0 291.0" className="lead" />
              <circle cx="927.0" cy="351.0" r="2.6" className="ldot" />
              <path d="M892.4 521.0 L892.4 617.0 L722.4 617.0" className="lead" />
              <circle cx="892.4" cy="521.0" r="2.6" className="ldot" />
              <path d="M684.5 349.0 L684.5 445.0" className="lead" />
              <circle cx="684.5" cy="349.0" r="2.6" className="ldot" />
              <path d="M762.5 474.0 L762.5 546.0 L702.5 546.0" className="lead" />
              <circle cx="762.5" cy="474.0" r="2.6" className="ldot" />
              <path d="M437.7 311.5 L437.7 407.5 L477.7 407.5" className="lead" />
              <circle cx="437.7" cy="311.5" r="2.6" className="ldot" />
              <path d="M1039.6 606.0 L1029.6 606.0 L1029.6 510.0" className="lead" />
              <circle cx="1039.6" cy="606.0" r="2.6" className="ldot" />
              <path d="M494.0 485.0 L494.0 557.0 L309.4 557.0" className="lead" />
              <circle cx="494.0" cy="485.0" r="2.6" className="ldot" />
              <g className="chip">
                <rect x="148.4" y="416.0" width="83" height="40" rx="3" />
                <text x="159.4" y="433.0" className="t">
                  {"commit"}
                </text>
                <text x="159.4" y="448.0" className="s">
                  {"git push"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="83.1" y="138.5" width="144" height="40" rx="3" />
                <text x="94.1" y="155.5" className="t">
                  {"build"}
                </text>
                <text x="94.1" y="170.5" className="s">
                  {"planned together"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="683.5" y="141.0" width="106" height="40" rx="3" />
                <text x="694.5" y="158.0" className="t">
                  {"test"}
                </text>
                <text x="694.5" y="173.0" className="s">
                  {"paths match"}
                </text>
              </g>
              <g className="chip">
                <rect x="866.5" y="251.0" width="121" height="40" rx="3" />
                <text x="877.5" y="268.0" className="t">
                  {"release"}
                </text>
                <text x="877.5" y="283.0" className="s">
                  {"workflow step"}
                </text>
              </g>
              <g className="chip">
                <rect x="608.4" y="597.0" width="114" height="40" rx="3" />
                <text x="619.4" y="614.0" className="t">
                  {"deploy"}
                </text>
                <text x="619.4" y="629.0" className="s">
                  {"your runners"}
                </text>
              </g>
              <g className="chip chip-d">
                <rect x="589.5" y="425.0" width="190" height="40" rx="3" />
                <text x="600.5" y="442.0" className="t">
                  {"fmt"}
                </text>
                <text x="600.5" y="457.0" className="s">
                  {"passed before, skipped"}
                </text>
              </g>
              <g className="chip chip-d">
                <rect x="516.5" y="526.0" width="206" height="40" rx="3" />
                <text x="527.5" y="543.0" className="t">
                  {"docs"}
                </text>
                <text x="527.5" y="558.0" className="s">
                  {"paths unchanged, not run"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="477.7" y="387.5" width="113" height="40" rx="3" />
                <text x="488.7" y="404.5" className="t">
                  {"shared step"}
                </text>
                <text x="488.7" y="419.5" className="s">
                  {"runs once"}
                </text>
              </g>
              <g className="chip">
                <rect x="938.1" y="490.0" width="183" height="40" rx="3" />
                <text x="949.1" y="507.0" className="t">
                  {"runners"}
                </text>
                <text x="949.1" y="522.0" className="s">
                  {"machines you register"}
                </text>
              </g>
              <g className="chip chip-d">
                <rect x="170.4" y="544.0" width="278" height="26" rx="3" />
                <text x="181.4" y="561.5" className="t">
                  {"next push starts the loop again"}
                </text>
              </g>
              <g transform="translate(40 610)">
                <rect x="0" y="-8" width="16" height="16" rx="2" fill="#e7f4ed" stroke="#1f8a5b" strokeWidth="1.3" />
                <text x="26" y="5" className="cap">
                  {"ran"}
                </text>
                <rect x="0" y="22" width="16" height="16" rx="2" fill="url(#hxlp)" stroke="#1c1c1c" />
                <text x="26" y="35" className="cap">
                  {"passed before, skipped"}
                </text>
                <rect x="0" y="52" width="16" height="16" rx="2" fill="none" stroke="rgba(28,28,28,.6)" strokeDasharray="2 3" />
                <text x="26" y="65" className="cap">
                  {"no matching paths, not run"}
                </text>
              </g>
            </svg>
          </figure>
        </div>
        <div className="r">
          <div className="pnl L">
            <span className="tab">
              <i />
              {"Five stages"}
            </span>
            <ol className="nrows">
              <li>
                <b>
                  {"Commit"}
                </b>
                <span>
                  {"Push from any git client. Lorx stores an ordinary git repository."}
                </span>
              </li>
              <li>
                <b>
                  {"Build"}
                </b>
                <span>
                  {"Workflows in "}
                  <code>
                    {".lorx/actions"}
                  </code>
                  {" are planned together, and a shared step runs once."}
                </span>
              </li>
              <li>
                <b>
                  {"Test"}
                </b>
                <span>
                  {"Jobs with "}
                  <code>
                    {"paths"}
                  </code>
                  {" run only when a changed file matches. Steps that already passed are skipped."}
                </span>
              </li>
              <li>
                <b>
                  {"Release"}
                </b>
                <span>
                  {"A release step is a workflow step like any other, so it follows the same plan and cache."}
                </span>
              </li>
              <li>
                <b>
                  {"Deploy"}
                </b>
                <span>
                  {"A deploy step runs on your runners, the machines you register with Lorx."}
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
              {"Fig. 03 · one graph, keyed steps"}
            </figcaption>
            <svg viewBox="0 0 640 560" className="ill" role="img" aria-label="One graph. A shared step feeds lint, test and docs. lint passed before with the same key and is skipped, test runs, docs has no changed path and does not run.">
              <defs>
                <pattern id="hxgr" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                </pattern>
                <pattern id="hggr" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                </pattern>
                <marker id="argr" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arw" />
                </marker>
                <marker id="aggr" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                </marker>
              </defs>
              <polygon points="14.2,297.0 343.3,487.0 343.3,475.0 14.2,285.0" className="face" fill="url(#hxgr)" />
              <polygon points="629.1,322.0 343.3,487.0 343.3,475.0 629.1,310.0" className="side" />
              <polygon points="300.0,120.0 629.1,310.0 343.3,475.0 14.2,285.0" className="top" />
              <path d="M300.0 120.0 L14.2 285.0" className="grid" />
              <path d="M332.9 139.0 L47.1 304.0" className="grid" />
              <path d="M365.8 158.0 L80.0 323.0" className="grid" />
              <path d="M398.7 177.0 L112.9 342.0" className="grid" />
              <path d="M431.6 196.0 L145.8 361.0" className="grid" />
              <path d="M464.5 215.0 L178.8 380.0" className="grid" />
              <path d="M497.5 234.0 L211.7 399.0" className="grid" />
              <path d="M530.4 253.0 L244.6 418.0" className="grid" />
              <path d="M563.3 272.0 L277.5 437.0" className="grid" />
              <path d="M596.2 291.0 L310.4 456.0" className="grid" />
              <path d="M629.1 310.0 L343.3 475.0" className="grid" />
              <path d="M300.0 120.0 L629.1 310.0" className="grid" />
              <path d="M267.1 139.0 L596.2 329.0" className="grid" />
              <path d="M234.2 158.0 L563.3 348.0" className="grid" />
              <path d="M201.3 177.0 L530.4 367.0" className="grid" />
              <path d="M168.4 196.0 L497.5 386.0" className="grid" />
              <path d="M135.5 215.0 L464.5 405.0" className="grid" />
              <path d="M102.5 234.0 L431.6 424.0" className="grid" />
              <path d="M69.6 253.0 L398.7 443.0" className="grid" />
              <path d="M36.7 272.0 L365.8 462.0" className="grid" />
              <path d="M253.2 253.0 L317.3 290.0 L403.9 240.0 L461.1 273.0" className="dash" />
              <path d="M253.2 253.0 L317.3 290.0 L313.0 292.5 L370.1 325.5" className="bright" />
              <path d="M253.2 253.0 L317.3 290.0 L222.1 345.0 L279.2 378.0" className="dot" />
              <polygon points="159.7,235.0 222.1,271.0 222.1,257.0 159.7,221.0" className="gface" fill="url(#hggr)" />
              <polygon points="284.4,235.0 222.1,271.0 222.1,257.0 284.4,221.0" className="gside" />
              <polygon points="222.1,185.0 284.4,221.0 222.1,257.0 159.7,221.0" className="gtop" />
              <polygon points="159.7,215.0 222.1,251.0 222.1,237.0 159.7,201.0" className="gface" fill="url(#hggr)" />
              <polygon points="284.4,215.0 222.1,251.0 222.1,237.0 284.4,201.0" className="gside" />
              <polygon points="222.1,165.0 284.4,201.0 222.1,237.0 159.7,201.0" className="gtop" />
              <polygon points="431.6,290.0 490.5,324.0 490.5,284.0 431.6,250.0" className="face" fill="url(#hxgr)" />
              <polygon points="549.4,290.0 490.5,324.0 490.5,284.0 549.4,250.0" className="side" />
              <polygon points="490.5,216.0 549.4,250.0 490.5,284.0 431.6,250.0" className="ctop" />
              <polygon points="490.5,216.0 549.4,250.0 490.5,284.0 431.6,250.0" className="hatchonly" fill="url(#hxgr)" />
              <polygon points="340.7,342.5 399.6,376.5 399.6,336.5 340.7,302.5" className="gface" fill="url(#hggr)" />
              <polygon points="458.5,342.5 399.6,376.5 399.6,336.5 458.5,302.5" className="gside" />
              <polygon points="399.6,268.5 458.5,302.5 399.6,336.5 340.7,302.5" className="gtop" />
              <polygon points="308.7,321.0 367.5,355.0 308.7,389.0 249.8,355.0" className="dot gfill" />
              <polygon points="249.8,395.0 308.7,429.0 308.7,389.0 249.8,355.0" className="dot gfill" />
              <polygon points="367.5,395.0 308.7,429.0 308.7,389.0 367.5,355.0" className="dot gfill" />
              <path d="M222.1 201.0 L202.1 201.0 L202.1 121.0" className="lead" />
              <circle cx="222.1" cy="201.0" r="2.6" className="ldot" />
              <path d="M490.5 250.0 L490.5 176.0 L480.5 176.0" className="lead" />
              <circle cx="490.5" cy="250.0" r="2.6" className="ldot" />
              <path d="M399.6 302.5 L399.6 326.5 L469.6 326.5" className="lead" />
              <circle cx="399.6" cy="302.5" r="2.6" className="ldot" />
              <path d="M308.7 355.0 L308.7 465.0 L248.7 465.0" className="lead" />
              <circle cx="308.7" cy="355.0" r="2.6" className="ldot" />
              <g className="chip chip-g">
                <rect x="145.6" y="101.0" width="113" height="40" rx="3" />
                <text x="156.6" y="118.0" className="t">
                  {"shared step"}
                </text>
                <text x="156.6" y="133.0" className="s">
                  {"runs once"}
                </text>
              </g>
              <g className="chip chip-d">
                <rect x="377.5" y="156.0" width="206" height="40" rx="3" />
                <text x="388.5" y="173.0" className="t">
                  {"lint"}
                </text>
                <text x="388.5" y="188.0" className="s">
                  {"same key passed, skipped"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="459.6" y="306.5" width="175" height="40" rx="3" />
                <text x="470.6" y="323.5" className="t">
                  {"test"}
                </text>
                <text x="470.6" y="338.5" className="s">
                  {"changed file matches"}
                </text>
              </g>
              <g className="chip chip-d">
                <rect x="145.7" y="445.0" width="206" height="40" rx="3" />
                <text x="156.7" y="462.0" className="t">
                  {"docs"}
                </text>
                <text x="156.7" y="477.0" className="s">
                  {"no changed path, not run"}
                </text>
              </g>
              <g className="chip chip-ink">
                <rect x="24.0" y="27.0" width="286" height="26" rx="3" />
                <text x="35.0" y="44.5" className="t">
                  {"key = command + settings + files"}
                </text>
              </g>
            </svg>
          </figure>
          <aside className="sidecar s-r">
            <p className="k">
              {"On your laptop"}
            </p>
            <h3>
              {"Same engine"}
            </h3>
            <p>
              <code>
                {"bit run"}
              </code>
              {" uses the planner and runner the server uses."}
            </p>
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
                {" bit run --list   "}
                <span className="c">
                  {"# the plan, and what would be skipped"}
                </span>
              </pre>
            </div>
          </aside>
        </div>
        <div className="r">
          <div className="pnl R rsv">
            <span className="tab">
              <i />
              {"CI"}
            </span>
            <h2>
              {"Only what changed. "}
              <em>
                {"Never what passed."}
              </em>
            </h2>
            <ol className="nrows two">
              <li>
                <span>
                  <b>
                    {"One graph"}
                  </b>
                  {"Workflows in "}
                  <code>
                    {".lorx/actions"}
                  </code>
                  {" are planned together. A step shared by several jobs runs once."}
                </span>
              </li>
              <li>
                <span>
                  <b>
                    {"Only what changed"}
                  </b>
                  {"Jobs with "}
                  <code>
                    {"paths"}
                  </code>
                  {" run only when a changed file matches."}
                </span>
              </li>
              <li>
                <span>
                  <b>
                    {"Nothing that passed"}
                  </b>
                  {"Each step is keyed by its command, settings and files. If that key passed before, the step is skipped."}
                </span>
              </li>
            </ol>
            <div className="pfoot">
              <span className="rule" />
              <a href="/benchmarks">
                {"See it measured →"}
              </a>
            </div>
          </div>
        </div>
        <div className="r">
          <div className="pnl L">
            <span className="tab">
              <i />
              {"The forge"}
            </span>
            <h2>
              {"Code, review and CI "}
              <em>
                {"in one place."}
              </em>
            </h2>
            <div className="fcells">
              <div>
                <svg viewBox="0 0 200 150" className="ill glyph" aria-hidden="true">
                  <defs>
                    <pattern id="hxggit" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                      <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                    </pattern>
                    <pattern id="hgggit" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                      <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                    </pattern>
                    <marker id="arggit" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                      <path d="M1 1.5 6 4 1 6.5" className="arw" />
                    </marker>
                    <marker id="agggit" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                      <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                    </marker>
                  </defs>
                  <polygon points="22.1,81.0 100.0,126.0 100.0,104.0 22.1,59.0" className="face" fill="url(#hxggit)" />
                  <polygon points="177.9,81.0 100.0,126.0 100.0,104.0 177.9,59.0" className="side" />
                  <polygon points="100.0,14.0 177.9,59.0 100.0,104.0 22.1,59.0" className="top" />
                  <path d="M91.3 39.0 L48.0 64.0" className="solid" />
                  <path d="M74.0 49.0 L104.3 66.5 L78.3 81.5" className="bright" />
                  <circle cx="48.0" cy="64.0" r="3" className="ldot" />
                  <circle cx="78.3" cy="81.5" r="3.2" className="spot" />
                </svg>
                <small>
                  {"Git"}
                </small>
                <b>
                  {"Real git repositories"}
                </b>
                <p>
                  {"Clone, push and pull with any git client over HTTPS or SSH. Take your code anywhere."}
                </p>
              </div>
              <div>
                <svg viewBox="0 0 200 150" className="ill glyph" aria-hidden="true">
                  <defs>
                    <pattern id="hxgcr" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                      <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                    </pattern>
                    <pattern id="hggcr" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                      <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                    </pattern>
                    <marker id="argcr" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                      <path d="M1 1.5 6 4 1 6.5" className="arw" />
                    </marker>
                    <marker id="aggcr" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                      <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                    </marker>
                  </defs>
                  <polygon points="22.1,81.0 91.3,121.0 91.3,113.0 22.1,73.0" className="face" fill="url(#hxgcr)" />
                  <polygon points="160.6,81.0 91.3,121.0 91.3,113.0 160.6,73.0" className="side" />
                  <polygon points="91.3,33.0 160.6,73.0 91.3,113.0 22.1,73.0" className="top" />
                  <polygon points="56.7,59.0 126.0,99.0 126.0,91.0 56.7,51.0" className="face" fill="url(#hxgcr)" />
                  <polygon points="195.3,59.0 126.0,99.0 126.0,91.0 195.3,51.0" className="side" />
                  <polygon points="126.0,11.0 195.3,51.0 126.0,91.0 56.7,51.0" className="ctop" />
                  <polygon points="126.0,11.0 195.3,51.0 126.0,91.0 56.7,51.0" className="hatchonly" fill="url(#hxgcr)" />
                  <path d="M117.3 26.0 L160.6 51.0" className="bright" />
                  <path d="M103.5 34.0 L134.6 52.0" className="faint" />
                </svg>
                <small>
                  {"Review"}
                </small>
                <b>
                  {"Change requests"}
                </b>
                <p>
                  {"Open, review line by line, and merge. Auto-merge when ready, branch rules for protected branches."}
                </p>
              </div>
              <div>
                <svg viewBox="0 0 200 150" className="ill glyph" aria-hidden="true">
                  <defs>
                    <pattern id="hxglocal" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                      <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                    </pattern>
                    <pattern id="hgglocal" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                      <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                    </pattern>
                    <marker id="arglocal" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                      <path d="M1 1.5 6 4 1 6.5" className="arw" />
                    </marker>
                    <marker id="agglocal" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                      <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                    </marker>
                  </defs>
                  <polygon points="30.7,76.0 117.3,126.0 117.3,120.0 30.7,70.0" className="face" fill="url(#hxglocal)" />
                  <polygon points="186.6,86.0 117.3,126.0 117.3,120.0 186.6,80.0" className="side" />
                  <polygon points="100.0,30.0 186.6,80.0 117.3,120.0 30.7,70.0" className="top" />
                  <polygon points="30.7,70.0 35.9,73.0 35.9,23.0 30.7,20.0" className="face" fill="url(#hxglocal)" />
                  <polygon points="105.2,33.0 35.9,73.0 35.9,23.0 105.2,-17.0" className="side" />
                  <polygon points="100.0,-20.0 105.2,-17.0 35.9,23.0 30.7,20.0" className="top" />
                  <path d="M100.0 36.0 L75.8 22.0" className="faint" />
                  <path d="M87.9 9.0 L53.2 29.0" className="bright" />
                  <path d="M87.9 19.0 L61.9 34.0" className="faint" />
                </svg>
                <small>
                  {"Local"}
                </small>
                <b>
                  {"Same engine on your laptop"}
                </b>
                <p>
                  <code>
                    {"bit run"}
                  </code>
                  {" uses the planner and runner the server uses."}
                </p>
              </div>
              <div>
                <svg viewBox="0 0 200 150" className="ill glyph" aria-hidden="true">
                  <defs>
                    <pattern id="hxgreview" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                      <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                    </pattern>
                    <pattern id="hggreview" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                      <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                    </pattern>
                    <marker id="argreview" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                      <path d="M1 1.5 6 4 1 6.5" className="arw" />
                    </marker>
                    <marker id="aggreview" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                      <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                    </marker>
                  </defs>
                  <polygon points="30.7,86.0 100.0,126.0 100.0,116.0 30.7,76.0" className="face" fill="url(#hxgreview)" />
                  <polygon points="169.3,86.0 100.0,126.0 100.0,116.0 169.3,76.0" className="side" />
                  <polygon points="100.0,36.0 169.3,76.0 100.0,116.0 30.7,76.0" className="top" />
                  <polygon points="72.3,76.0 100.0,92.0 100.0,66.0 72.3,50.0" className="gface" fill="url(#hggreview)" />
                  <polygon points="127.7,76.0 100.0,92.0 100.0,66.0 127.7,50.0" className="gside" />
                  <polygon points="100.0,34.0 127.7,50.0 100.0,66.0 72.3,50.0" className="gtop" />
                  <path d="M65.4 56.0 L86.1 68.0" className="dot" />
                </svg>
                <small>
                  {"Review engine"}
                </small>
                <b>
                  {"Breaking-change review"}
                </b>
                <p>
                  <code>
                    {"bit review"}
                  </code>
                  {" flags breaking changes to public APIs, routes and migrations."}
                </p>
              </div>
              <div>
                <svg viewBox="0 0 200 150" className="ill glyph" aria-hidden="true">
                  <defs>
                    <pattern id="hxgrunners" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                      <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                    </pattern>
                    <pattern id="hggrunners" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                      <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                    </pattern>
                    <marker id="argrunners" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                      <path d="M1 1.5 6 4 1 6.5" className="arw" />
                    </marker>
                    <marker id="aggrunners" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                      <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                    </marker>
                  </defs>
                  <polygon points="34.2,84.0 100.0,122.0 100.0,110.0 34.2,72.0" className="face" fill="url(#hxgrunners)" />
                  <polygon points="165.8,84.0 100.0,122.0 100.0,110.0 165.8,72.0" className="side" />
                  <polygon points="100.0,34.0 165.8,72.0 100.0,110.0 34.2,72.0" className="top" />
                  <polygon points="34.2,66.0 100.0,104.0 100.0,92.0 34.2,54.0" className="face" fill="url(#hxgrunners)" />
                  <polygon points="165.8,66.0 100.0,104.0 100.0,92.0 165.8,54.0" className="side" />
                  <polygon points="100.0,16.0 165.8,54.0 100.0,92.0 34.2,54.0" className="top" />
                  <polygon points="34.2,48.0 100.0,86.0 100.0,74.0 34.2,36.0" className="gface" fill="url(#hggrunners)" />
                  <polygon points="165.8,48.0 100.0,86.0 100.0,74.0 165.8,36.0" className="gside" />
                  <polygon points="100.0,-2.0 165.8,36.0 100.0,74.0 34.2,36.0" className="gtop" />
                </svg>
                <small>
                  {"Runners"}
                </small>
                <b>
                  {"Your machines"}
                </b>
                <p>
                  {"Any machine with bit can take jobs. Register it with a one-time token."}
                </p>
              </div>
              <div>
                <svg viewBox="0 0 200 150" className="ill glyph" aria-hidden="true">
                  <defs>
                    <pattern id="hxgmcp" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                      <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                    </pattern>
                    <pattern id="hggmcp" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                      <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                    </pattern>
                    <marker id="argmcp" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                      <path d="M1 1.5 6 4 1 6.5" className="arw" />
                    </marker>
                    <marker id="aggmcp" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                      <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                    </marker>
                  </defs>
                  <polygon points="39.4,81.0 100.0,116.0 100.0,86.0 39.4,51.0" className="inkface" />
                  <polygon points="160.6,81.0 100.0,116.0 100.0,86.0 160.6,51.0" className="inkside" />
                  <polygon points="100.0,16.0 160.6,51.0 100.0,86.0 39.4,51.0" className="inktop" />
                  <path d="M130.3 83.5 L173.6 108.5" className="bright" />
                  <path d="M167.66342589419574 106.5 V124.5 A14.636574105804266 8.450429999999999 0 0 0 196.93657410580428 124.5 V106.5" className="gface" fill="url(#hggmcp)" />
                  <path d="M167.66342589419574 124.5 A14.636574105804266 8.450429999999999 0 0 0 196.93657410580428 124.5" className="solid" />
                  <ellipse cx="182.3" cy="106.5" rx="14.636574105804266" ry="8.450429999999999" className="gtop" />
                </svg>
                <small>
                  {"Agents"}
                </small>
                <b>
                  {"MCP"}
                </b>
                <p>
                  {"Agents read runs, logs and change requests through the hosted MCP endpoint with a Lorx token."}
                </p>
              </div>
            </div>
          </div>
        </div>
        <div className="r">
          <figure className="art al end">
            <span className="cnr a" />
            <span className="cnr b" />
            <span className="cnr c" />
            <span className="cnr d" />
            <figcaption className="cap">
              {"Fig. 04 · one push, four steps"}
            </figcaption>
            <svg viewBox="0 0 640 560" className="ill" role="img" aria-label="Four steps rising: your code lands, Lorx plans CI, review, merge.">
              <defs>
                <pattern id="hxsr" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                </pattern>
                <pattern id="hgsr" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                </pattern>
                <marker id="arsr" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arw" />
                </marker>
                <marker id="agsr" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                </marker>
              </defs>
              <path d="M50.8 195.0 L438.8 419.0" className="dot" />
              <polygon points="120.1,195.0 199.8,241.0 199.8,211.0 120.1,165.0" className="face" fill="url(#hxsr)" />
              <polygon points="329.7,166.0 199.8,241.0 199.8,211.0 329.7,136.0" className="side" />
              <polygon points="250.0,90.0 329.7,136.0 199.8,211.0 120.1,165.0" className="top" />
              <polygon points="199.8,241.0 279.4,287.0 279.4,211.0 199.8,165.0" className="face" fill="url(#hxsr)" />
              <polygon points="409.3,212.0 279.4,287.0 279.4,211.0 409.3,136.0" className="side" />
              <polygon points="329.7,90.0 409.3,136.0 279.4,211.0 199.8,165.0" className="top" />
              <polygon points="279.4,287.0 359.1,333.0 359.1,211.0 279.4,165.0" className="face" fill="url(#hxsr)" />
              <polygon points="489.0,258.0 359.1,333.0 359.1,211.0 489.0,136.0" className="side" />
              <polygon points="409.3,90.0 489.0,136.0 359.1,211.0 279.4,165.0" className="top" />
              <polygon points="359.1,333.0 438.8,379.0 438.8,211.0 359.1,165.0" className="gface" fill="url(#hgsr)" />
              <polygon points="568.7,304.0 438.8,379.0 438.8,211.0 568.7,136.0" className="gside" />
              <polygon points="489.0,90.0 568.7,136.0 438.8,211.0 359.1,165.0" className="gtop" />
              <path d="M159.9 203.0 L159.9 282.0 L73.9 282.0" className="lead" />
              <circle cx="159.9" cy="203.0" r="2.6" className="ldot" />
              <path d="M239.6 226.0 L239.6 328.0 L153.6 328.0" className="lead" />
              <circle cx="239.6" cy="226.0" r="2.6" className="ldot" />
              <path d="M319.3 249.0 L319.3 374.0 L233.3 374.0" className="lead" />
              <circle cx="319.3" cy="249.0" r="2.6" className="ldot" />
              <path d="M399.0 272.0 L399.0 420.0 L313.0 420.0" className="lead" />
              <circle cx="399.0" cy="272.0" r="2.6" className="ldot" />
              <g className="chip">
                <rect x="-20.1" y="262.0" width="114" height="40" rx="3" />
                <text x="-9.1" y="279.0" className="t">
                  {"push"}
                </text>
                <text x="-9.1" y="294.0" className="s">
                  {"any git tool"}
                </text>
              </g>
              <g className="chip">
                <rect x="21.6" y="308.0" width="152" height="40" rx="3" />
                <text x="32.6" y="325.0" className="t">
                  {"plan"}
                </text>
                <text x="32.6" y="340.0" className="s">
                  {"skips what passed"}
                </text>
              </g>
              <g className="chip">
                <rect x="139.3" y="354.0" width="114" height="40" rx="3" />
                <text x="150.3" y="371.0" className="t">
                  {"review"}
                </text>
                <text x="150.3" y="386.0" className="s">
                  {"line by line"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="219.0" y="400.0" width="114" height="40" rx="3" />
                <text x="230.0" y="417.0" className="t">
                  {"merge"}
                </text>
                <text x="230.0" y="432.0" className="s">
                  {"branch rules"}
                </text>
              </g>
            </svg>
          </figure>
          <aside className="sidecar s-r light">
            <p className="k">
              {"One push"}
            </p>
            <h3>
              {"From push to merge."}
            </h3>
            <ol>
              <li>
                <b>
                  {"Your code lands on Lorx."}
                </b>
                {" Push from any git tool."}
              </li>
              <li>
                <b>
                  {"Lorx plans CI."}
                </b>
                {" It works out which jobs the change affects and skips steps that already passed."}
              </li>
              <li>
                <b>
                  {"Review."}
                </b>
                {" Open a change request and discuss it line by line."}
              </li>
              <li>
                <b>
                  {"Merge."}
                </b>
                {" Merge when ready, or let it merge itself. Branch rules keep protected branches behind review."}
              </li>
            </ol>
            <div className="hero-actions">
              <a className="btn " href="/benchmarks">
                <span className="btn-face">
                  {"See benchmarks"}
                </span>
              </a>
              <a className="btn btn-ghost" href={await docsUrl()}>
                <span className="btn-face">
                  {"Read the docs"}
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
