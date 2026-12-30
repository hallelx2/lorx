import type { CSSProperties } from "react";
/* Generated from the approved mockup pricing.html. Shared chrome lives in PublicChrome. */
export const bodyClass = "";

export function PricingMain() {
  return (
    <main id="main">
    <section className="page-hero center">
      <div className="wrap">
        <p className="crumb">
          {"Pricing"}
        </p>
        <h1>
          {"Start free. "}
          <em>
            {"Pro"}
          </em>
          {" is coming soon."}
        </h1>
        <p className="dek">
          {"Run fast CI on your own machine and keep your code on Lorx. Hosted runs on Lorx are coming soon. Prices are not decided yet."}
        </p>
      </div>
    </section>
    <section className="sec tight">
      <div className="wrap">
        <div className="tiers">
          <article className="tier">
            <h3>
              {"Free"}
            </h3>
            <p className="price">
              {"Free"}
            </p>
            <p className="for">
              {"To start, and for side projects"}
            </p>
            <ul>
              <li>
                {"Fast CI on your own machine with bit"}
              </li>
              <li>
                {"Public and private repositories"}
              </li>
              <li>
                {"Change requests with reviews and comments"}
              </li>
              <li>
                {"Protected branches"}
              </li>
              <li>
                {"Bring your GitHub repositories, pull requests included"}
              </li>
            </ul>
            <a className="btn " href="/sign-up">
              <span className="btn-face">
                {"Get started free"}
              </span>
            </a>
          </article>
          <article className="tier featured">
            <span className="soon-tag" style={{"alignSelf":"flex-start","marginBottom":"12px"} as CSSProperties}>
              {"Coming soon"}
            </span>
            <h3>
              {"Pro"}
            </h3>
            <p className="price">
              {"Pricing soon"}
            </p>
            <p className="for">
              {"For teams that ship every day"}
            </p>
            <ul>
              <li>
                {"Everything in Free"}
              </li>
              <li>
                {"More CI minutes on Lorx, once hosted runs open"}
              </li>
              <li>
                {"Checks on every change request"}
              </li>
              <li>
                {"Secrets for your workflows"}
              </li>
              <li>
                {"Priority support"}
              </li>
            </ul>
            <a className="btn btn-light" href="/sign-up">
              <span className="btn-face">
                {"Start free, upgrade later"}
              </span>
            </a>
          </article>
          <article className="tier">
            <h3>
              {"Self-hosted"}
            </h3>
            <p className="price">
              {"AGPL-3.0"}
            </p>
            <p className="for">
              {"Run Lorx on your own metal"}
            </p>
            <ul>
              <li>
                {"The same binary as lorx.space"}
              </li>
              <li>
                {"SQLite or Postgres"}
              </li>
              <li>
                {"Your own runners"}
              </li>
              <li>
                {"Commercial licence available for private modifications"}
              </li>
            </ul>
            <a className="btn " href="/runners">
              <span className="btn-face">
                {"Self-hosting guide"}
              </span>
            </a>
          </article>
        </div>
        <p className="note">
          {"Plan prices and CI minute allowances are undecided. How many minutes each plan gets will be published before hosted runs open."}
        </p>
      </div>
    </section>
    <section className="sec tight">
      <div className="wrap">
        <p className="kicker">
          {"Plans"}
        </p>
        <h2>
          {"Questions about plans"}
        </h2>
        <div className="faq">
          <details open>
            <summary>
              {"What does Free include?"}
            </summary>
            <p>
              {"Your repositories, change requests, and fast CI on your own machine with bit. When hosted runs open, Free includes CI minutes on Lorx each month."}
            </p>
          </details>
          <details>
            <summary>
              {"When do hosted runs and Pro open?"}
            </summary>
            <p>
              {"They are coming soon. Hosted runs on Lorx are not available yet."}
            </p>
          </details>
          <details>
            <summary>
              {"Can I bring my repositories from GitHub?"}
            </summary>
            <p>
              {"Yes. "}
              <code>
                {"bit import github owner/name"}
              </code>
              {" brings a GitHub repository's pull requests across, with their comments and reviews."}
            </p>
          </details>
          <details>
            <summary>
              {"What if I want to leave?"}
            </summary>
            <p>
              {"Your code is plain git. Clone it and go."}
            </p>
          </details>
        </div>
      </div>
    </section>
    </main>
  );
}
