// Auth form wired to lorx-server. Layout follows the approved public auth design.
import Link from "next/link";
import { PageBehaviors } from "../behaviors/PageBehaviors";

export const registerMeta = { title: "Get started · Lorx", description: "Create a Lorx account or sign in." };

export function RegisterView({ initial }: { initial?: "signin" | "signup" }) {
  return (
    <>
      <main id="main" className="auth-wrap" data-auth-initial={initial ?? ""}>
        <aside className="auth-side" aria-label="Why Lorx">
          <div>
            <p className="kicker">Lorx</p>
            <h2>
              Fast CI you can <em>trust.</em>
            </h2>
            <ul>
              <li>Runs only what changed</li>
              <li>Change requests and reviews</li>
              <li>Bring your GitHub work with you</li>
            </ul>
          </div>
          <img src="/site/3d/mark-light.png" alt="" />
        </aside>
        <div className="auth-form">
        <div className="auth-card" data-od-id="auth-panel">
          <div className="auth-tabs" role="tablist" aria-label="Account access" data-tabs="">
            {"\n      "}
            <button role="tab" id="tab-create" aria-selected="true" aria-controls="create">
              {"Create account"}
            </button>
            {"\n      "}
            <button role="tab" id="tab-signin" aria-selected="false" aria-controls="signin" tabIndex={-1}>
              {"Sign in"}
            </button>
            {"\n    "}
          </div>
          {"\n\n    "}
          {"\n    "}
          <div id="create" role="tabpanel" aria-labelledby="tab-create">
            {"\n      "}
            <div data-step-wrap="">
              {"\n        "}
              <h1 data-step-title="">
                {"Create your Lorx account"}
              </h1>
              {"\n        "}
              <p className="sub" data-step-sub="">
                {"It takes a minute. Then add Lorx as a remote and push."}
              </p>
              {"\n        "}
              <div className="progress" aria-label="Sign-up progress">
                <div className="on" data-p="1">
                  <i></i>
                  {"Details"}
                </div>
                <div data-p="2">
                  <i></i>
                  {"Hosting"}
                </div>
                <div data-p="3">
                  <i></i>
                  {"Verify"}
                </div>
              </div>
              {"\n\n        "}
              <form className="form" data-step="1" noValidate>
                {"\n          "}
                <fieldset style={{ border: "0", padding: "0", margin: "0" } as React.CSSProperties}>
                  <legend className="label">
                    {"Account type"}
                  </legend>
                  {"\n            "}
                  <div className="choice">
                    <label>
                      <input type="radio" name="type" value="personal" defaultChecked />
                      <b>
                        {"Personal"}
                      </b>
                      <span>
                        {"For your own projects"}
                      </span>
                    </label>
                    <label>
                      <input type="radio" name="type" value="team" />
                      <b>
                        {"Team"}
                      </b>
                      <span>
                        {"For a team or company"}
                      </span>
                    </label>
                  </div>
                </fieldset>
                {"\n          "}
                <div className="form-row">
                  {"\n            "}
                  <div className="field-wrap">
                    <label className="label" htmlFor="r-first">
                      {"Name"}
                    </label>
                    <input className="input" id="r-first" required autoComplete="name" />
                    <p className="err">
                      {"Enter your name."}
                    </p>
                  </div>
                  {"\n            "}
                  <div className="field-wrap">
                    <label className="label" htmlFor="r-last">
                      {"Username"}
                    </label>
                    <input className="input" id="r-last" required pattern="[a-z0-9][a-z0-9-]{1,38}" autoComplete="username" placeholder="your-handle" />
                    <p className="err">
                      {"Use 2–39 lowercase letters, numbers or dashes."}
                    </p>
                  </div>
                  {"\n          "}
                </div>
                {"\n          "}
                <div className="field-wrap" data-company="" hidden>
                  <label className="label" htmlFor="r-company">
                    {"Team name"}
                  </label>
                  <input className="input" id="r-company" required autoComplete="organization" />
                  <p className="err">
                    {"Enter your team name."}
                  </p>
                </div>
                {"\n          "}
                <div className="field-wrap">
                  <label className="label" htmlFor="r-email">
                    {"Email"}
                  </label>
                  <input className="input" id="r-email" type="email" required autoComplete="email" placeholder="you@example.com" />
                  <p className="err">
                    {"Enter a valid email address."}
                  </p>
                </div>
                {"\n          "}
                <div className="field-wrap">
                  <label className="label" htmlFor="r-pw">
                    {"Password"}
                  </label>
                  {"\n            "}
                  <div className="pw">
                    <input className="input" id="r-pw" type="password" required minLength={8} autoComplete="new-password" aria-describedby="pw-lbl" />
                    <button type="button" className="eye" aria-label="Show password" aria-pressed="false" data-eye="r-pw">
                      <svg width="20" height="20">
                        <use href="#i-eye"></use>
                      </svg>
                    </button>
                  </div>
                  {"\n            "}
                  <div className="strength" data-s="0" aria-hidden="true">
                    <i></i>
                    <i></i>
                    <i></i>
                    <i></i>
                  </div>
                  <p className="strength-lbl" id="pw-lbl">
                    {"Use 8+ characters with a mix of letters, numbers and symbols."}
                  </p>
                  <p className="err">
                    {"Password must be at least 8 characters."}
                  </p>
                </div>
                {"\n          "}
                <label className="check">
                  <input type="checkbox" required />
                  {" "}
                  <span>
                    {"I agree to the "}
                    <a href="/terms">
                      {"Terms"}
                    </a>
                    {" and "}
                    <a href="/privacy">
                      {"Privacy Policy"}
                    </a>
                    {"."}
                  </span>
                </label>
                {"\n          "}
                <button className="btn btn-accent btn-lg" type="submit">
                  {"Continue"}
                </button>
                {"\n        "}
              </form>
              {"\n\n        "}
              <form className="form" data-step="2" noValidate hidden>
                {"\n          "}
                <fieldset style={{ border: "0", padding: "0", margin: "0" } as React.CSSProperties}>
                  <legend className="sr-only">
                    {"Choose your plan"}
                  </legend>
                  {"\n            "}
                  <div className="choice" data-plans="">
                    {"\n              "}
                    <label>
                      <input type="radio" name="plan" value="free" defaultChecked />
                      <b>
                        {"Free"}
                      </b>
                      <span className="price">
                        {"Free"}
                      </span>
                      <span>
                        {"Fast CI with bit, your repositories and change requests"}
                      </span>
                    </label>
                    {"\n              "}
                    <label>
                      <input type="radio" name="plan" value="pro" />
                      <b>
                        {"Pro"}
                      </b>
                      <span className="price">
                        {"Coming soon"}
                      </span>
                      <span>
                        {"Start on Free now, and we'll tell you the day Pro opens"}
                      </span>
                    </label>
                    {"\n            "}
                  </div>
                </fieldset>
                {"\n          "}
                <Link href="/pricing" className="link" target="_blank">
                  {"Compare the plans "}
                  <svg>
                    <use href="#i-arrow"></use>
                  </svg>
                </Link>
                {"\n          "}
                <div className="form-actions">
                  <button type="button" className="btn btn-ghost btn-lg" data-back="">
                    {"Back"}
                  </button>
                  <button className="btn btn-accent btn-lg" type="submit">
                    {"Continue"}
                  </button>
                </div>
                {"\n        "}
              </form>
              {"\n\n        "}
              <form className="form" data-step="3" noValidate hidden>
                {"\n          "}
                <p className="body">
                  {"We sent a 6-digit code to "}
                  <b data-email-echo=""></b>
                  {". Enter it below."}
                </p>
                {"\n          "}
                <div className="otp" data-otp="">
                  <input className="input" inputMode="numeric" maxLength={1} pattern="[0-9]" required aria-label="Digit 1" />
                  <input className="input" inputMode="numeric" maxLength={1} pattern="[0-9]" required aria-label="Digit 2" />
                  <input className="input" inputMode="numeric" maxLength={1} pattern="[0-9]" required aria-label="Digit 3" />
                  <input className="input" inputMode="numeric" maxLength={1} pattern="[0-9]" required aria-label="Digit 4" />
                  <input className="input" inputMode="numeric" maxLength={1} pattern="[0-9]" required aria-label="Digit 5" />
                  <input className="input" inputMode="numeric" maxLength={1} pattern="[0-9]" required aria-label="Digit 6" />
                </div>
                {"\n          "}
                <p className="resend">
                  {"Didn't get it? "}
                  <button type="button" data-resend="">
                    {"Resend code"}
                  </button>
                  {" "}
                  <span data-timer=""></span>
                </p>
                {"\n          "}
                <p className="small">
                  {"Prototype: any 6 digits will verify."}
                </p>
                {"\n          "}
                <div className="form-actions">
                  <button type="button" className="btn btn-ghost btn-lg" data-back="">
                    {"Back"}
                  </button>
                  <button className="btn btn-accent btn-lg" type="submit">
                    {"Verify & create account"}
                  </button>
                </div>
                {"\n        "}
              </form>
              {"\n      "}
            </div>
            {"\n\n      "}
            <div className="done" data-done="" hidden role="status">
              {"\n        "}
              <span className="ico">
                <svg>
                  <use href="#i-check"></use>
                </svg>
              </span>
              {"\n        "}
              <h2>
                {"Welcome to Lorx, "}
                <span data-name=""></span>
              </h2>
              {"\n        "}
              <p className="body" style={{ marginTop: "12px" } as React.CSSProperties}>
                {"Your "}
                <b data-plan-name=""></b>
                {" account is ready. Add Lorx as a remote and push your first repository."}
              </p>
              {"\n        "}
              <div style={{ marginTop: "30px", display: "flex", gap: "12px", justifyContent: "center", flexWrap: "wrap" } as React.CSSProperties}>
                <Link href="/dashboard" className="btn btn-dark btn-lg">
                  {"Open your dashboard"}
                </Link>
                <Link href="/#bit" className="btn btn-ghost btn-lg">
                  {"Install bit"}
                </Link>
              </div>
              {"\n      "}
            </div>
            {"\n    "}
          </div>
          {"\n\n    "}
          {"\n    "}
          <div id="signin" role="tabpanel" aria-labelledby="tab-signin" hidden>
            {"\n      "}
            <div data-signin-view="">
              {"\n        "}
              <h1>
                {"Welcome back!"}
              </h1>
              {"\n        "}
              <p className="sub">
                {"Please enter your details."}
              </p>
              {"\n        "}
              <form className="form" id="signin-form" noValidate>
                {"\n          "}
                <div className="field-wrap">
                  <label className="label" htmlFor="s-email">
                    {"Email"}
                  </label>
                  <input className="input" id="s-email" type="email" required autoComplete="email" />
                  <p className="err">
                    {"Enter a valid email address."}
                  </p>
                </div>
                {"\n          "}
                <div className="field-wrap">
                  <label className="label" htmlFor="s-pw">
                    {"Password"}
                  </label>
                  <div className="pw">
                    <input className="input" id="s-pw" type="password" required autoComplete="current-password" />
                    <button type="button" className="eye" aria-label="Show password" aria-pressed="false" data-eye="s-pw">
                      <svg width="20" height="20">
                        <use href="#i-eye"></use>
                      </svg>
                    </button>
                  </div>
                  <p className="err">
                    {"Enter your password."}
                  </p>
                </div>
                {"\n          "}
                <div className="meta-row">
                  <label className="check">
                    <input type="checkbox" defaultChecked />
                    {" Keep me signed in"}
                  </label>
                  <button type="button" className="lnk" data-forgot="">
                    {"Forgot Password?"}
                  </button>
                </div>
                {"\n          "}
                <button className="btn btn-accent btn-lg" type="submit">
                  {"Sign In"}
                </button>
                {"\n          "}
                <div className="divider">
                  {"or continue with"}
                </div>
                {"\n          "}
                <div className="alt">
                  <button type="button" className="btn btn-ghost" data-onclick-toast="GitHub sign-in is not connected in this prototype.">
                    <svg>
                      <use href="#i-github"></use>
                    </svg>
                    {"GitHub"}
                  </button>
                  <button type="button" className="btn btn-ghost" data-passkey="" hidden>
                    <svg>
                      <use href="#i-key"></use>
                    </svg>
                    {"Passkey"}
                  </button>
                </div>
                {"\n        "}
              </form>
              {"\n      "}
            </div>
            {"\n      "}
            <div data-reset-view="" hidden>
              {"\n        "}
              <h1>
                {"Reset your password"}
              </h1>
              {"\n        "}
              <p className="sub">
                {"Enter your email and we'll send you a reset link."}
              </p>
              {"\n        "}
              <form className="form" id="reset-form" noValidate>
                {"\n          "}
                <div className="field-wrap">
                  <label className="label" htmlFor="rs-email">
                    {"Email"}
                  </label>
                  <input className="input" id="rs-email" type="email" required autoComplete="email" />
                  <p className="err">
                    {"Enter a valid email address."}
                  </p>
                </div>
                {"\n          "}
                <div className="form-actions">
                  <button type="button" className="btn btn-ghost btn-lg" data-back-signin="">
                    {"Back"}
                  </button>
                  <button className="btn btn-accent btn-lg" type="submit">
                    {"Send reset link"}
                  </button>
                </div>
                {"\n        "}
              </form>
              {"\n      "}
            </div>
            {"\n    "}
          </div>
          {"\n    "}
          <p className="fine">
            {"Protected by end-to-end encryption and two-factor authentication. "}
            <Link href="/about#security">
              {"Learn more"}
            </Link>
          </p>
          {"\n  "}
        </div>
        </div>
      </main>
      <div className="toast" role="status" aria-live="polite"></div>
      <PageBehaviors page="register" />
    </>
  );
}
