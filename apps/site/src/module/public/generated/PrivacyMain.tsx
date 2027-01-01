import type { CSSProperties } from "react";
/* Generated from the approved mockup privacy.html. Shared chrome lives in PublicChrome. */
export const bodyClass = "";

export function PrivacyMain() {
  return (
    <main id="main">
    <section className="page-hero">
      <div className="wrap">
        <p className="crumb">
          {"Legal"}
        </p>
        <h1>
          {"Privacy policy"}
        </h1>
        <p className="dek">
          {"How Lorx collects, uses and protects your information. Effective January 1, 2027."}
        </p>
      </div>
    </section>
    <section className="sec tight">
      <div className="wrap legal">
        <h2>
          {"Who we are"}
        </h2>
        <p>
          {"Lorx is an open-source code forge and CI service at lorx.space. It is operated by Oludele Halleluyah in Nigeria. In this policy, \"we\" and \"Lorx\" mean the operator of the service. This policy covers the Lorx website, the hosted Lorx service and the accounts on it. If you run Lorx yourself on your own server, the person who runs that server decides how your data is handled, and this policy does not apply to it."}
        </p>
        <h2>
          {"What we collect"}
        </h2>
        <ul>
          <li>
            <strong>{"Account details. "}</strong>
            {"Your email address and username. If you sign up with a password, we store a hash of it, never the password itself."}
          </li>
          <li>
            <strong>{"Google sign-in. "}</strong>
            {"If you sign in with Google, Google shares your Google account ID, your verified email address, your name and your profile picture with us, through the openid, email and profile scopes."}
          </li>
          <li>
            <strong>{"GitHub sign-in. "}</strong>
            {"If you sign in with GitHub, GitHub shares your GitHub user ID and your email address with us."}
          </li>
          <li>
            <strong>{"Your content. "}</strong>
            {"Repositories and the code you push, and the issues, change requests, comments and other content you add."}
          </li>
          <li>
            <strong>{"CI data. "}</strong>
            {"Workflow runs, their logs and their results."}
          </li>
          <li>
            <strong>{"Technical data. "}</strong>
            {"IP addresses and server logs, such as the time, the page or API call requested and the browser or client used. We also keep an audit log of security events on your account, such as sign-ins."}
          </li>
          <li>
            <strong>{"Cookies. "}</strong>
            {"We only use cookies that the service needs: a session cookie to keep you signed in, a CSRF cookie to protect forms and requests, and short-lived cookies that keep a sign-up or a Google or GitHub sign-in secure. We do not use advertising or tracking cookies."}
          </li>
        </ul>
        <h2>
          {"How we use it"}
        </h2>
        <p>
          {"We use this information to create and secure your account, sign you in, host your repositories, run CI, send service emails such as sign-up codes and password resets, prevent abuse, fix problems and improve Lorx. We do not sell your personal information, and we do not use it for advertising."}
        </p>
        <h2>
          {"Google user data"}
        </h2>
        <p>
          {"We use the information we receive from Google only to sign you in, create your Lorx account and show who you are signed in as. We do not use Google user data for advertising, we do not sell it, and we do not share it with anyone except the providers that host and run Lorx for us. Lorx's use and transfer of information received from Google APIs follows the "}
          <a href="https://developers.google.com/terms/api-services-user-data-policy">
            {"Google API Services User Data Policy"}
          </a>
          {", including its Limited Use requirements. You can disconnect Google from your account settings, or remove Lorx's access from your "}
          <a href="https://myaccount.google.com/connections">
            {"Google account connections"}
          </a>
          {"."}
        </p>
        <h2>
          {"Third parties"}
        </h2>
        <p>
          {"We share information only with the providers that help us run Lorx, and only as far as they need it to provide their service:"}
        </p>
        <ul>
          <li>
            <strong>{"Google. "}</strong>
            {"Google sign-in, and Google Cloud, which hosts the Lorx server."}
          </li>
          <li>
            <strong>{"GitHub. "}</strong>
            {"GitHub sign-in, and the GitHub CI bridge if you connect a GitHub repository."}
          </li>
          <li>
            <strong>{"Cloudflare. "}</strong>
            {"Serves the Lorx website and sits in front of the service, so it processes requests and IP addresses."}
          </li>
          <li>
            <strong>{"Spacemail. "}</strong>
            {"Delivers Lorx's email, such as sign-up codes and password resets."}
          </li>
        </ul>
        <p>
          {"We may also share information if the law requires it, or to protect Lorx, our users or others."}
        </p>
        <h2>
          {"Retention"}
        </h2>
        <p>
          {"We keep your account details and content while your account exists. Security audit events are kept for up to 365 days. Server logs are kept for as long as we need them to run and secure the service. Deleted repositories can be restored for a limited time before they are removed for good. Backups may keep copies for a short time after deletion."}
        </p>
        <h2>
          {"Deletion and your choices"}
        </h2>
        <p>
          {"You can ask us to see, correct, export or delete your personal information and your account. Email "}
          <a href="mailto:hello@lorx.space">
            {"hello@lorx.space"}
          </a>
          {" from the address on your account, and we will reply and carry out the request within a reasonable time. Some records may be kept where the law requires it or to protect the service against abuse."}
        </p>
        <h2>
          {"Security"}
        </h2>
        <p>
          {"Lorx is served over HTTPS. Passwords are stored only as hashes, and session and CSRF cookies protect signed-in requests. Access to production systems is limited. No service is completely secure, so please use a strong, unique password and tell us if you think your account has been compromised."}
        </p>
        <h2>
          {"Children"}
        </h2>
        <p>
          {"Lorx is not meant for children under 13, and we do not knowingly collect their personal information. If you believe a child under 13 has given us personal information, contact us and we will delete it."}
        </p>
        <h2>
          {"Changes"}
        </h2>
        <p>
          {"We may update this policy. When we do, we will change the effective date at the top of this page, and we will tell users about significant changes."}
        </p>
        <h2>
          {"Contact"}
        </h2>
        <p>
          {"Questions about privacy can be sent to "}
          <a href="mailto:hello@lorx.space">
            {"hello@lorx.space"}
          </a>
          {". Lorx is operated by Oludele Halleluyah, Nigeria."}
        </p>
        <p style={{"marginTop":"32px"} as CSSProperties}>
          {"Contact: "}
          <a href="mailto:hello@lorx.space">
            {"hello@lorx.space"}
          </a>
        </p>
      </div>
    </section>
    </main>
  );
}
