/* Generated from the approved mockup runners.html. Shared chrome lives in PublicChrome. */
export const bodyClass = "v7";

export function RunnersMain() {
  return (
    <main id="main">
    <section className="stage">
      <div className="stage-in">
        <div className="r">
          <div className="pnl L">
            <span className="tab">
              <i />
              {"Runners and self-hosting"}
            </span>
            <h1>
              {"Your machines. "}
              <em>
                {"Your forge."}
              </em>
            </h1>
            <p className="dek">
              {"Lorx is one open-source Rust binary, "}
              <code>
                {"lorx serve"}
              </code>
              {". Run it yourself, and make any machine with bit a runner. Hosted runs on Lorx are coming soon."}
            </p>
            <div className="hero-actions">
              <a className="btn " href="#self-host">
                <span className="btn-face">
                  {"Self-host quickstart"}
                </span>
              </a>
              <div className="cmd">
                <code id="run-cmd">
                  {"curl -fsSL https://lorx.space/install-runner.sh | sh -s -- --token … --service"}
                </code>
                <button type="button" className="copy" data-copy="#run-cmd">
                  {"Copy"}
                </button>
              </div>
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
              {"Fig. 01 · one server, any machines"}
            </figcaption>
            <svg viewBox="0 0 640 580" className="ill" role="img" aria-label="A Lorx server in the middle, linked to three runner machines. One runner carries the label runner: gpu.">
              <defs>
                <pattern id="hxrh" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                </pattern>
                <pattern id="hgrh" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                </pattern>
                <marker id="arrh" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arw" />
                </marker>
                <marker id="agrh" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                </marker>
              </defs>
              <polygon points="-26.4,322.0 320.0,522.0 320.0,510.0 -26.4,310.0" className="face" fill="url(#hxrh)" />
              <polygon points="666.4,322.0 320.0,522.0 320.0,510.0 666.4,310.0" className="side" />
              <polygon points="320.0,110.0 666.4,310.0 320.0,510.0 -26.4,310.0" className="top" />
              <path d="M320.0 110.0 L-26.4 310.0" className="grid" />
              <path d="M354.6 130.0 L8.2 330.0" className="grid" />
              <path d="M389.3 150.0 L42.9 350.0" className="grid" />
              <path d="M423.9 170.0 L77.5 370.0" className="grid" />
              <path d="M458.6 190.0 L112.2 390.0" className="grid" />
              <path d="M493.2 210.0 L146.8 410.0" className="grid" />
              <path d="M527.8 230.0 L181.4 430.0" className="grid" />
              <path d="M562.5 250.0 L216.1 450.0" className="grid" />
              <path d="M597.1 270.0 L250.7 470.0" className="grid" />
              <path d="M631.8 290.0 L285.4 490.0" className="grid" />
              <path d="M666.4 310.0 L320.0 510.0" className="grid" />
              <path d="M320.0 110.0 L666.4 310.0" className="grid" />
              <path d="M285.4 130.0 L631.8 330.0" className="grid" />
              <path d="M250.7 150.0 L597.1 350.0" className="grid" />
              <path d="M216.1 170.0 L562.5 370.0" className="grid" />
              <path d="M181.4 190.0 L527.8 390.0" className="grid" />
              <path d="M146.8 210.0 L493.2 410.0" className="grid" />
              <path d="M112.2 230.0 L458.6 430.0" className="grid" />
              <path d="M77.5 250.0 L423.9 450.0" className="grid" />
              <path d="M42.9 270.0 L389.3 470.0" className="grid" />
              <path d="M8.2 290.0 L354.6 490.0" className="grid" />
              <path d="M-26.4 310.0 L320.0 510.0" className="grid" />
              <path d="M320.0 310.0 L311.3 315.0 L181.4 240.0" className="dash" />
              <path d="M320.0 310.0 L380.6 275.0 L519.2 355.0" className="dash" />
              <path d="M320.0 310.0 L181.4 390.0 L198.8 400.0" className="dash" />
              <polygon points="129.5,240.0 181.4,270.0 181.4,259.0 129.5,229.0" className="face" fill="url(#hxrh)" />
              <polygon points="233.4,240.0 181.4,270.0 181.4,259.0 233.4,229.0" className="side" />
              <polygon points="181.4,199.0 233.4,229.0 181.4,259.0 129.5,229.0" className="top" />
              <polygon points="129.5,224.0 181.4,254.0 181.4,243.0 129.5,213.0" className="face" fill="url(#hxrh)" />
              <polygon points="233.4,224.0 181.4,254.0 181.4,243.0 233.4,213.0" className="side" />
              <polygon points="181.4,183.0 233.4,213.0 181.4,243.0 129.5,213.0" className="top" />
              <polygon points="129.5,208.0 181.4,238.0 181.4,227.0 129.5,197.0" className="face" fill="url(#hxrh)" />
              <polygon points="233.4,208.0 181.4,238.0 181.4,227.0 233.4,197.0" className="side" />
              <polygon points="181.4,167.0 233.4,197.0 181.4,227.0 129.5,197.0" className="top" />
              <polygon points="233.4,310.0 320.0,360.0 320.0,240.0 233.4,190.0" className="inkface" />
              <polygon points="406.6,310.0 320.0,360.0 320.0,240.0 406.6,190.0" className="inkside" />
              <polygon points="320.0,140.0 406.6,190.0 320.0,240.0 233.4,190.0" className="inktop" />
              <polygon points="233.4,190.0 320.0,240.0 320.0,232.0 233.4,182.0" className="gface" fill="url(#hgrh)" />
              <polygon points="406.6,190.0 320.0,240.0 320.0,232.0 406.6,182.0" className="gside" />
              <polygon points="320.0,132.0 406.6,182.0 320.0,232.0 233.4,182.0" className="gtop" />
              <polygon points="467.2,355.0 519.2,385.0 519.2,374.0 467.2,344.0" className="face" fill="url(#hxrh)" />
              <polygon points="571.1,355.0 519.2,385.0 519.2,374.0 571.1,344.0" className="side" />
              <polygon points="519.2,314.0 571.1,344.0 519.2,374.0 467.2,344.0" className="top" />
              <polygon points="467.2,339.0 519.2,369.0 519.2,358.0 467.2,328.0" className="face" fill="url(#hxrh)" />
              <polygon points="571.1,339.0 519.2,369.0 519.2,358.0 571.1,328.0" className="side" />
              <polygon points="519.2,298.0 571.1,328.0 519.2,358.0 467.2,328.0" className="top" />
              <polygon points="467.2,323.0 519.2,353.0 519.2,342.0 467.2,312.0" className="gface" fill="url(#hgrh)" />
              <polygon points="571.1,323.0 519.2,353.0 519.2,342.0 571.1,312.0" className="gside" />
              <polygon points="519.2,282.0 571.1,312.0 519.2,342.0 467.2,312.0" className="gtop" />
              <polygon points="146.8,400.0 198.8,430.0 198.8,419.0 146.8,389.0" className="face" fill="url(#hxrh)" />
              <polygon points="250.7,400.0 198.8,430.0 198.8,419.0 250.7,389.0" className="side" />
              <polygon points="198.8,359.0 250.7,389.0 198.8,419.0 146.8,389.0" className="top" />
              <polygon points="146.8,384.0 198.8,414.0 198.8,403.0 146.8,373.0" className="face" fill="url(#hxrh)" />
              <polygon points="250.7,384.0 198.8,414.0 198.8,403.0 250.7,373.0" className="side" />
              <polygon points="198.8,343.0 250.7,373.0 198.8,403.0 146.8,373.0" className="top" />
              <polygon points="146.8,368.0 198.8,398.0 198.8,387.0 146.8,357.0" className="face" fill="url(#hxrh)" />
              <polygon points="250.7,368.0 198.8,398.0 198.8,387.0 250.7,357.0" className="side" />
              <polygon points="198.8,327.0 250.7,357.0 198.8,387.0 146.8,357.0" className="top" />
              <path d="M320.0 182.0 L320.0 126.0" className="lead" />
              <circle cx="320.0" cy="182.0" r="2.6" className="ldot" />
              <path d="M181.4 197.0 L171.4 127.0" className="lead" />
              <circle cx="181.4" cy="197.0" r="2.6" className="ldot" />
              <path d="M519.2 312.0 L529.2 246.0" className="lead" />
              <circle cx="519.2" cy="312.0" r="2.6" className="ldot" />
              <path d="M198.8 357.0 L198.8 477.0 L178.8 477.0" className="lead" />
              <circle cx="198.8" cy="357.0" r="2.6" className="ldot" />
              <g className="chip chip-ink">
                <rect x="251.5" y="106.0" width="137" height="40" rx="3" />
                <text x="262.5" y="123.0" className="t">
                  {"lorx serve"}
                </text>
                <text x="262.5" y="138.0" className="s">
                  {"one Rust binary"}
                </text>
              </g>
              <g className="chip">
                <rect x="129.9" y="107.0" width="83" height="40" rx="3" />
                <text x="140.9" y="124.0" className="t">
                  {"runner"}
                </text>
                <text x="140.9" y="139.0" className="s">
                  {"a laptop"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="472.7" y="226.0" width="113" height="40" rx="3" />
                <text x="483.7" y="243.0" className="t">
                  {"runner: gpu"}
                </text>
                <text x="483.7" y="258.0" className="s">
                  {"label"}
                </text>
              </g>
              <g className="chip">
                <rect x="137.3" y="457.0" width="83" height="40" rx="3" />
                <text x="148.3" y="474.0" className="t">
                  {"runner"}
                </text>
                <text x="148.3" y="489.0" className="s">
                  {"a server"}
                </text>
              </g>
            </svg>
          </figure>
          <aside className="sidecar s-r">
            <p className="k">
              {"Labels"}
            </p>
            <h3>
              {"Route jobs to the right box."}
            </h3>
            <p>
              {"Route jobs with labels, for example "}
              <code>
                {"runner: gpu"}
              </code>
              {"."}
            </p>
          </aside>
        </div>
        <div className="r">
          <div className="pnl R">
            <span className="tab">
              <i />
              {"Runners"}
            </span>
            <h2>
              {"Any machine "}
              <em>
                {"can be a runner."}
              </em>
            </h2>
            <p className="lead">
              {"One command installs bit if it is missing, registers the machine with a one-time token, and can keep it running as a service. Mint the token in Settings → Runners; it lasts one hour."}
            </p>
            <div className="code">
              <div className="code-top">
                <span>
                  {"Linux and macOS"}
                </span>
                <button type="button" className="copy" data-copy="#runner-page-cmd">
                  {"Copy"}
                </button>
              </div>
              <pre id="runner-page-cmd">
                {"curl -fsSL https://lorx.space/install-runner.sh | sh -s -- --token lorx_rr_… --service"}
              </pre>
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
              {"Fig. 02 · token, register, service"}
            </figcaption>
            <svg viewBox="0 0 640 440" className="ill" role="img" aria-label="Mint a one-time token in Settings, Runners. It lasts one hour. The machine registers with it and can keep running as a service.">
              <defs>
                <pattern id="hxrt" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                </pattern>
                <pattern id="hgrt" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                </pattern>
                <marker id="arrt" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arw" />
                </marker>
                <marker id="agrt" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                </marker>
              </defs>
              <path d="M110.0 200.0 L439.1 390.0" className="bright" />
              <path d="M110.0 200.0 L439.1 390.0" className="flow" />
              <polygon points="23.4,200.0 110.0,250.0 110.0,238.0 23.4,188.0" className="face" fill="url(#hxrt)" />
              <polygon points="196.6,200.0 110.0,250.0 110.0,238.0 196.6,188.0" className="side" />
              <polygon points="110.0,138.0 196.6,188.0 110.0,238.0 23.4,188.0" className="top" />
              <path d="M110.0 154.0 L168.9 188.0" className="faint" />
              <path d="M90.4 165.3 L131.6 189.1" className="faint" />
              <path d="M70.7 176.7 L129.6 210.7" className="faint" />
              <path d="M51.1 188.0 L92.3 211.8" className="faint" />
              <polygon points="218.3,287.5 278.9,322.5 278.9,316.5 218.3,281.5" className="gface" fill="url(#hgrt)" />
              <polygon points="322.2,297.5 278.9,322.5 278.9,316.5 322.2,291.5" className="gside" />
              <polygon points="261.6,256.5 322.2,291.5 278.9,316.5 218.3,281.5" className="gtop" />
              <polygon points="228.6,281.5 278.9,310.5 278.9,306.5 228.6,277.5" className="face" fill="url(#hxrt)" />
              <polygon points="311.8,291.5 278.9,310.5 278.9,306.5 311.8,287.5" className="side" />
              <polygon points="261.6,258.5 311.8,287.5 278.9,306.5 228.6,277.5" className="top" />
              <polygon points="352.5,390.0 439.1,440.0 439.1,426.0 352.5,376.0" className="face" fill="url(#hxrt)" />
              <polygon points="525.7,390.0 439.1,440.0 439.1,426.0 525.7,376.0" className="side" />
              <polygon points="439.1,326.0 525.7,376.0 439.1,426.0 352.5,376.0" className="top" />
              <polygon points="352.5,370.0 439.1,420.0 439.1,406.0 352.5,356.0" className="face" fill="url(#hxrt)" />
              <polygon points="525.7,370.0 439.1,420.0 439.1,406.0 525.7,356.0" className="side" />
              <polygon points="439.1,306.0 525.7,356.0 439.1,406.0 352.5,356.0" className="top" />
              <polygon points="352.5,350.0 439.1,400.0 439.1,386.0 352.5,336.0" className="gface" fill="url(#hgrt)" />
              <polygon points="525.7,350.0 439.1,400.0 439.1,386.0 525.7,336.0" className="gside" />
              <polygon points="439.1,286.0 525.7,336.0 439.1,386.0 352.5,336.0" className="gtop" />
              <path d="M110.0 188.0 L110.0 118.0" className="lead" />
              <circle cx="110.0" cy="188.0" r="2.6" className="ldot" />
              <path d="M270.2 282.5 L270.2 392.5" className="lead" />
              <circle cx="270.2" cy="282.5" r="2.6" className="ldot" />
              <path d="M439.1 336.0 L429.1 260.0" className="lead" />
              <circle cx="439.1" cy="336.0" r="2.6" className="ldot" />
              <g className="chip">
                <rect x="25.0" y="105.0" width="170" height="26" rx="3" />
                <text x="36.0" y="122.5" className="t">
                  {"Settings → Runners"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="167.2" y="372.5" width="206" height="40" rx="3" />
                <text x="178.2" y="389.5" className="t">
                  {"lorx_rr_…"}
                </text>
                <text x="178.2" y="404.5" className="s">
                  {"one-time, lasts one hour"}
                </text>
              </g>
              <g className="chip">
                <rect x="357.1" y="240.0" width="144" height="40" rx="3" />
                <text x="368.1" y="257.0" className="t">
                  {"--service"}
                </text>
                <text x="368.1" y="272.0" className="s">
                  {"keeps it running"}
                </text>
              </g>
            </svg>
          </figure>
          <aside className="sidecar s-l light">
            <p className="k">
              {"Without --service"}
            </p>
            <p>
              {"Start the runner with "}
              <code>
                {"bit runner run"}
              </code>
              {"."}
            </p>
          </aside>
        </div>
        <div className="r">
          <div className="pnl L">
            <span className="tab">
              <i />
              {"Self-host"}
            </span>
            <h2 id="self-host">
              {"One binary. "}
              <em>
                {"SQLite or Postgres."}
              </em>
            </h2>
            <p className="lead">
              <code>
                {"lorx serve"}
              </code>
              {" runs git hosting, the REST API, "}
              <code>
                {"/mcp"}
              </code>
              {", auth, change requests, the actions and review engines. The server needs git 2.45 or later."}
            </p>
            <div className="pgrid stack">
              <div className="code">
                <div className="code-top">
                  <span>
                    {"From source"}
                  </span>
                  <button type="button" className="copy" data-copy="#src-cmd">
                    {"Copy"}
                  </button>
                </div>
                <pre id="src-cmd">
                  {"git clone https://github.com/hallelx2/lorx && cd lorx\ncargo run --release -p lorx-server --bin lorx -- serve\ncurl -sS http://127.0.0.1:4040/api/v1/health"}
                </pre>
              </div>
              <div className="code">
                <div className="code-top">
                  <span>
                    {"lorx.toml"}
                  </span>
                  <button type="button" className="copy" data-copy="#toml">
                    {"Copy"}
                  </button>
                </div>
                <pre id="toml">
                  {"listen = \"0.0.0.0:4040\"\ndata_dir = \"/var/lib/lorx\"\npublic_url = \"https://git.example.com\"\n\n[auth]\nsignup_open = true\n\n[ssh]\nlisten = \"0.0.0.0:2222\""}
                </pre>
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
              {"Fig. 03 · file, env, flags"}
            </figcaption>
            <svg viewBox="0 0 640 480" className="ill" role="img" aria-label="lorx serve with SQLite or Postgres, configured by a TOML file, then LORX_ environment variables, then flags. Later sources win.">
              <defs>
                <pattern id="hxsh" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="5" className="hl" />
                </pattern>
                <pattern id="hgsh" width="4.5" height="4.5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <line x1="0" y1="0" x2="0" y2="4.5" className="hlg" />
                </pattern>
                <marker id="arsh" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arw" />
                </marker>
                <marker id="agsh" viewBox="0 0 8 8" refX="6" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                  <path d="M1 1.5 6 4 1 6.5" className="arwg" />
                </marker>
              </defs>
              <path d="M302.0 280.0 L388.6 330.0" className="dash" />
              <path d="M198.0 280.0 L111.4 330.0" className="dash" />
              <polygon points="146.1,250.0 250.0,310.0 250.0,200.0 146.1,140.0" className="face" fill="url(#hxsh)" />
              <polygon points="353.9,250.0 250.0,310.0 250.0,200.0 353.9,140.0" className="side" />
              <polygon points="250.0,80.0 353.9,140.0 250.0,200.0 146.1,140.0" className="top" />
              <path d="M250.0 98.0 L322.7 140.0" className="faint" />
              <path d="M225.8 112.0 L276.7 141.4" className="faint" />
              <path d="M201.5 126.0 L274.2 168.0" className="faint" />
              <path d="M177.3 140.0 L228.2 169.4" className="faint" />
              <path d="M373.02970670022125 285.0 V345.0 A41.47029329977875 23.942884999999993 0 0 0 455.97029329977875 345.0 V285.0" className="face" fill="url(#hxsh)" />
              <path d="M373.02970670022125 345.0 A41.47029329977875 23.942884999999993 0 0 0 455.97029329977875 345.0" className="solid" />
              <ellipse cx="414.5" cy="285.0" rx="41.47029329977875" ry="23.942884999999993" className="top" />
              <path d="M44.02970670022125 285.0 V345.0 A41.47029329977875 23.942884999999993 0 0 0 126.97029329977875 345.0 V285.0" className="gface" fill="url(#hgsh)" />
              <path d="M44.02970670022125 345.0 A41.47029329977875 23.942884999999993 0 0 0 126.97029329977875 345.0" className="solid" />
              <ellipse cx="85.5" cy="285.0" rx="41.47029329977875" ry="23.942884999999993" className="gtop" />
              <polygon points="163.4,100.0 250.0,150.0 250.0,142.0 163.4,92.0" className="face" fill="url(#hxsh)" />
              <polygon points="336.6,100.0 250.0,150.0 250.0,142.0 336.6,92.0" className="side" />
              <polygon points="250.0,42.0 336.6,92.0 250.0,142.0 163.4,92.0" className="top" />
              <polygon points="163.4,66.0 250.0,116.0 250.0,108.0 163.4,58.0" className="face" fill="url(#hxsh)" />
              <polygon points="336.6,66.0 250.0,116.0 250.0,108.0 336.6,58.0" className="side" />
              <polygon points="250.0,8.0 336.6,58.0 250.0,108.0 163.4,58.0" className="top" />
              <polygon points="163.4,32.0 250.0,82.0 250.0,74.0 163.4,24.0" className="gface" fill="url(#hgsh)" />
              <polygon points="336.6,32.0 250.0,82.0 250.0,74.0 336.6,24.0" className="gside" />
              <polygon points="250.0,-26.0 336.6,24.0 250.0,74.0 163.4,24.0" className="gtop" />
              <path d="M250.0 140.0 L250.0 100.0" className="dot" />
              <path d="M414.5 285.0 L414.5 255.0 L454.5 255.0" className="lead" />
              <circle cx="414.5" cy="285.0" r="2.6" className="ldot" />
              <path d="M85.5 285.0 L85.5 405.0 L45.5 405.0" className="lead" />
              <circle cx="85.5" cy="285.0" r="2.6" className="ldot" />
              <path d="M154.7 91.0 L120 91.0" className="lead" />
              <circle cx="154.7" cy="91.0" r="2.6" className="ldot" />
              <path d="M154.7 57.0 L120 57.0" className="lead" />
              <circle cx="154.7" cy="57.0" r="2.6" className="ldot" />
              <path d="M154.7 23.0 L120 23.0" className="lead" />
              <circle cx="154.7" cy="23.0" r="2.6" className="ldot" />
              <path d="M250.0 140.0 L452.0 140.0 L452.0 65.0" className="lead" />
              <circle cx="250.0" cy="140.0" r="2.6" className="ldot" />
              <g className="chip">
                <rect x="454.5" y="235.0" width="160" height="40" rx="3" />
                <text x="465.5" y="252.0" className="t">
                  {"SQLite"}
                </text>
                <text x="465.5" y="267.0" className="s">
                  {"lorx.db by default"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="-83.5" y="385.0" width="129" height="40" rx="3" />
                <text x="-72.5" y="402.0" className="t">
                  {"Postgres"}
                </text>
                <text x="-72.5" y="417.0" className="s">
                  {"--database-url"}
                </text>
              </g>
              <g className="chip">
                <rect x="20.0" y="78.0" width="96" height="26" rx="3" />
                <text x="31.0" y="95.5" className="t">
                  {"lorx.toml"}
                </text>
              </g>
              <g className="chip">
                <rect x="20.0" y="44.0" width="72" height="26" rx="3" />
                <text x="31.0" y="61.5" className="t">
                  {"LORX_*"}
                </text>
              </g>
              <g className="chip chip-g">
                <rect x="20.0" y="10.0" width="63" height="26" rx="3" />
                <text x="31.0" y="27.5" className="t">
                  {"flags"}
                </text>
              </g>
              <g className="chip chip-ink">
                <rect x="400.0" y="45.0" width="104" height="40" rx="3" />
                <text x="411.0" y="62.0" className="t">
                  {"lorx serve"}
                </text>
                <text x="411.0" y="77.0" className="s">
                  {":4040"}
                </text>
              </g>
            </svg>
          </figure>
          <aside className="sidecar s-r light">
            <p className="k">
              {"Configuration"}
            </p>
            <ol>
              <li>
                <b>
                  {"Starts with defaults."}
                </b>
                {" Listens on 127.0.0.1:4040, stores data in ./data, SQLite at lorx.db. Mail goes to the server log until configured."}
              </li>
              <li>
                <b>
                  {"File, env, flags."}
                </b>
                {" Optional TOML file ("}
                <code>
                  {"--config"}
                </code>
                {" or "}
                <code>
                  {"LORX_CONFIG"}
                </code>
                {"), then "}
                <code>
                  {"LORX_*"}
                </code>
                {" environment variables, then flags. Later sources win."}
              </li>
              <li>
                <b>
                  {"lorx serve"}
                </b>
                {" "}
                <code>
                  {"--config"}
                </code>
                {", "}
                <code>
                  {"--data"}
                </code>
                {", "}
                <code>
                  {"--listen"}
                </code>
                {", "}
                <code>
                  {"--database-url"}
                </code>
                {"."}
              </li>
            </ol>
          </aside>
        </div>
      </div>
    </section>
    </main>
  );
}
