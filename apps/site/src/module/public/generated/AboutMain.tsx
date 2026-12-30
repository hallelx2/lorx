/* Generated from the approved mockup about.html. Shared chrome lives in PublicChrome. */
export const bodyClass = "";

export function AboutMain() {
  return (
    <main id="main">
    <section className="page-hero">
      <img className="art-side" src="/site/3d/cache.png" width="900" height="900" alt="" />
      <div className="wrap">
        <p className="crumb">
          {"About and open source"}
        </p>
        <h1>
          {"Open source. "}
          <em>
            {"AGPL-3.0."}
          </em>
          {" Written in Rust."}
        </h1>
        <p className="dek">
          {"Lorx is a git-compatible code forge with CI built in. Use it, change it and self-host it."}
        </p>
        <div className="hero-actions">
          <a className="btn " href="https://github.com/hallelx2/lorx">
            <span className="btn-face">
              {"Source on GitHub"}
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
    <section className="sec">
      <div className="wrap">
        <p className="kicker">
          {"Principles"}
        </p>
        <h2>
          {"What Lorx is built around."}
        </h2>
        <div className="grid-4">
          <article className="card">
            <span className="num">
              {"01"}
            </span>
            <h3>
              {"Git first"}
            </h3>
            <p>
              {"Your repository is always a real git repository you can take anywhere."}
            </p>
          </article>
          <article className="card">
            <span className="num">
              {"02"}
            </span>
            <h3>
              {"Your laptop is CI"}
            </h3>
            <p>
              {"What runs on your machine with bit is what Lorx runs."}
            </p>
          </article>
          <article className="card">
            <span className="num">
              {"03"}
            </span>
            <h3>
              {"No lock-in"}
            </h3>
            <p>
              {"Bring your history in, take it out whenever you like."}
            </p>
          </article>
          <article className="card">
            <span className="num">
              {"04"}
            </span>
            <h3>
              {"Fast by default"}
            </h3>
            <p>
              {"Work that already passed does not run twice."}
            </p>
          </article>
        </div>
      </div>
    </section>
    <section className="sec" id="licence">
      <div className="wrap">
        <p className="kicker">
          {"Licence"}
        </p>
        <h2>
          {"AGPL-3.0-only."}
        </h2>
        <p className="lead">
          {"You may use, change and self-host Lorx. If you run a modified version as a network service, you must offer its users the source of that version. Teams that need to modify Lorx and host it privately under different terms can write to "}
          <a href="mailto:hello@lorx.space">
            {"hello@lorx.space"}
          </a>
          {" about a commercial licence."}
        </p>
      </div>
    </section>
    <section className="sec" id="security">
      <div className="wrap">
        <p className="kicker">
          {"Security"}
        </p>
        <h2>
          {"Access you control."}
        </h2>
        <div className="grid-3">
          <article className="card">
            <span className="num">
              {"Branches"}
            </span>
            <h3>
              {"Branch rules"}
            </h3>
            <p>
              {"Keep direct pushes, force pushes and deletions off the branches that matter."}
            </p>
          </article>
          <article className="card">
            <span className="num">
              {"Tokens"}
            </span>
            <h3>
              {"Scoped access tokens"}
            </h3>
            <p>
              {"Each tool gets its own token, limited to the repositories and access it needs."}
            </p>
          </article>
          <article className="card">
            <span className="num">
              {"Confirm"}
            </span>
            <h3>
              {"Confirm what matters"}
            </h3>
            <p>
              {"Adding a key or creating a token asks for your password again."}
            </p>
          </article>
        </div>
        <p className="note">
          {"Security reports: see "}
          <a href="https://github.com/hallelx2/lorx/blob/main/SECURITY.md">
            {"SECURITY.md"}
          </a>
          {"."}
        </p>
      </div>
    </section>
    <section className="sec" id="contact">
      <div className="wrap">
        <p className="kicker">
          {"Contact"}
        </p>
        <h2>
          {"Say hello."}
        </h2>
        <p className="lead">
          {"Questions, press or partnerships: "}
          <a href="mailto:hello@lorx.space">
            {"hello@lorx.space"}
          </a>
          {"."}
        </p>
      </div>
    </section>
    </main>
  );
}
