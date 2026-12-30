// Full-page auth screens from the approved Lorx auth design, wired to lorx-server.
import { PageBehaviors } from "../behaviors/PageBehaviors";

export const registerMeta = { title: "Get started · Lorx", description: "Create a Lorx account or sign in." };

const EYE = (
  <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
    <path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z" />
    <circle cx="12" cy="12" r="3" />
  </svg>
);

const GITHUB = (
  <svg width="18" height="18" viewBox="0 0 16 16" aria-hidden="true">
    <path fill="#1c1c1c" d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.01 8.01 0 0016 8c0-4.42-3.58-8-8-8z" />
  </svg>
);

const GOOGLE = (
  <svg width="18" height="18" viewBox="0 0 48 48" aria-hidden="true">
    <path fill="#EA4335" d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z" />
    <path fill="#4285F4" d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z" />
    <path fill="#FBBC05" d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z" />
    <path fill="#34A853" d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z" />
  </svg>
);

const NOTE = (
  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#1f8a5b" strokeWidth="2" aria-hidden="true">
    <circle cx="12" cy="12" r="9" />
    <path d="M12 11v6M12 7.5v.5" />
  </svg>
);

function Social({ id }: { id: string }) {
  return (
    <>
      <div className="social" data-social={id} hidden>
        <button type="button" className="sbtn" data-github="" hidden>
          {GITHUB}
          <span>Continue with GitHub</span>
        </button>
        <button type="button" className="sbtn" data-google="" hidden>
          {GOOGLE}
          <span>Continue with Google</span>
        </button>
      </div>
      <div className="or" data-alt-divider="" hidden>
        <span>or</span>
      </div>
    </>
  );
}

function Art({ kind }: { kind: "signin" | "signup" | "success" | "recovery" }) {
  const copy =
    kind === "signup"
      ? { eyebrow: "Get started", title: <>Your result, <em>sooner.</em></>, lead: "bit run uses the same engine on your machine as on your runners. Push, and only what changed runs.", art: "signup" }
      : kind === "success"
        ? { eyebrow: "You’re in", title: <>One engine, laptop to <em>runner.</em></>, lead: "Install bit, add Lorx as a remote and push. Steps that already passed are skipped.", art: "signup" }
        : kind === "recovery"
          ? { eyebrow: "Account recovery", title: <>Fast CI you can <em>trust.</em></>, lead: "Steps that already passed are skipped, and every run shows what ran, what was skipped, and the logs.", art: "signin" }
          : { eyebrow: "Welcome back", title: <>Fast CI you can <em>trust.</em></>, lead: "Steps that already passed are skipped, and every run shows what ran, what was skipped, and the logs.", art: "signin" };
  return (
    <aside className="art" aria-label="Lorx" data-art={kind}>
      <a className="home" href="/" aria-label="Lorx home">
        <img src="/auth/lorx-wordmark.svg" alt="" width="96" height="26" />
      </a>
      <div className="art-copy">
        <div className="eyebrow" data-art-eyebrow="">{copy.eyebrow}</div>
        <h1 data-art-title="">{copy.title}</h1>
        <p className="lead" data-art-lead="">{copy.lead}</p>
      </div>
      <div className="stage" aria-hidden="true">
        <img data-art-signin="" src="/auth/illustration-signin.svg" alt="" hidden={copy.art !== "signin"} />
        <img data-art-signup="" src="/auth/illustration-signup.svg" alt="" hidden={copy.art !== "signup"} />
      </div>
      <div className="foot">
        <span>
          <b>Fastest in 20 of 24</b> benchmark tests against act, Forgejo Actions and GitLab Runner
        </span>
      </div>
    </aside>
  );
}

export function RegisterView({ initial }: { initial?: "signin" | "signup" }) {
  const signin = initial === "signin";
  return (
    <>
      <main id="main" className="auth" data-auth-initial={initial ?? ""}>
        <Art kind={signin ? "signin" : "signup"} />
        <section className="side">
          <div className="formwrap">
            <div className="panel">
              <div id="signin" data-signin-view="" hidden={!signin}>
                <h2>Welcome back</h2>
                <p className="sub">Sign in to see your runs, change requests and runners.</p>
                <p className="banner" data-banner="signin" hidden></p>
                <Social id="signin" />
                <form className="fields" id="signin-form" noValidate style={{ marginTop: 0 }}>
                  <label className="f field-wrap">
                    Email or username
                    <input className="t" id="s-email" name="username" autoComplete="username" required />
                    <p className="err">Enter your email or username.</p>
                  </label>
                  <label className="f field-wrap">
                    Password
                    <span className="in">
                      <input className="t" id="s-pw" type="password" autoComplete="current-password" required style={{ paddingRight: 46 }} />
                      <button className="eye" type="button" aria-label="Show password" aria-pressed="false" data-eye="s-pw">{EYE}</button>
                    </span>
                    <p className="err">Enter your password.</p>
                  </label>
                  <div className="between">
                    <label className="check">
                      <input type="checkbox" name="remember" defaultChecked /> Keep me signed in
                    </label>
                    <button type="button" className="lnk" data-forgot="">Forgot password?</button>
                  </div>
                  <button className="btn" type="submit">Sign in <span aria-hidden="true">→</span></button>
                </form>
                <p className="alt">New to Lorx?<a href="/sign-up">Create an account</a></p>
              </div>

              <div data-reset-view="" hidden>
                <h2 data-reset-heading="">Reset your password</h2>
                <p className="sub" data-reset-sub="">Enter your email and we’ll send you a reset link.</p>
                <p className="banner" data-banner="reset" hidden></p>
                <form className="fields" id="reset-form" noValidate>
                  <label className="f field-wrap">
                    Email
                    <input className="t" id="rs-email" type="email" autoComplete="email" required />
                    <p className="err">Enter a valid email address.</p>
                  </label>
                  <div className="btnrow">
                    <button type="button" className="ghost" data-back-signin="">Back</button>
                    <button className="btn" type="submit">Send reset link <span aria-hidden="true">→</span></button>
                  </div>
                </form>
                <p className="alt">Remembered it?<a href="/sign-in">Sign in</a></p>
              </div>

              <div data-reset-sent="" hidden>
                <div className="badge mail" aria-hidden="true">
                  <svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="#f6f6f4" strokeWidth="1.8">
                    <rect x="3" y="5.5" width="18" height="13" />
                    <path d="M3.5 6.5l8.5 6.5 8.5-6.5" stroke="#3fdc97" />
                  </svg>
                </div>
                <h2>Check your email</h2>
                <p className="sub">If <b data-reset-email=""></b> has an account, a reset link is on its way.</p>
                <div className="note">{NOTE}<span>The link works once and expires in 30 minutes. Opening it brings you back here to choose a new password.</span></div>
                <div className="resend">
                  <span>
                    Didn’t get it? <button type="button" data-reset-resend="" disabled>Send again</button>
                    <span className="cd" data-reset-timer=""></span>
                  </span>
                  <button type="button" className="lnk" data-reset-again="">Use another email</button>
                </div>
                <div className="stack">
                  <button type="button" className="ghost" data-back-signin="">Back to sign in</button>
                </div>
              </div>

              <div data-new-password="" hidden>
                <h2>Choose a new password</h2>
                <p className="sub">It replaces your old one, and signs you out everywhere else.</p>
                <p className="banner" data-banner="new-password" hidden></p>
                <form className="fields" id="new-password-form" noValidate>
                  <div className="field-wrap">
                    <label className="f">
                      New password
                      <span className="in">
                        <input className="t" id="np-pw" type="password" minLength={8} autoComplete="new-password" required style={{ paddingRight: 46 }} />
                        <button className="eye" type="button" aria-label="Show password" aria-pressed="false" data-eye="np-pw">{EYE}</button>
                      </span>
                    </label>
                    <div className="meter" data-np-meter="" data-s="0" aria-hidden="true"><i></i><i></i><i></i><i></i></div>
                    <p className="hint">Use 8+ characters with a mix of letters, numbers and symbols.</p>
                    <p className="err">Use at least 8 characters.</p>
                  </div>
                  <div className="btnrow">
                    <button type="button" className="ghost" data-np-cancel="">Cancel</button>
                    <button className="btn" type="submit">Set new password</button>
                  </div>
                </form>
              </div>

              <div data-reset-done="" hidden>
                <div className="badge" aria-hidden="true">
                  <svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="#fff" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round"><path d="M5 12.5l4.5 4.5L19 7.5" /></svg>
                </div>
                <h2>Password changed</h2>
                <p className="sub">Sign in with your new password. Every other session and reset link has stopped working.</p>
                <div className="stack">
                  <button type="button" className="btn" data-back-signin="">Sign in <span aria-hidden="true">→</span></button>
                </div>
              </div>

              <div id="create" data-signup-view="" hidden={signin}>
                <div data-step-wrap="">
                  <ol className="steps" aria-label="Progress">
                    <li data-p="1" aria-current="step"><span>01</span>Details</li>
                    <li data-p="2"><span>02</span>Plan</li>
                    <li data-p="3"><span>03</span>Verify</li>
                  </ol>
                  <h2 data-step-title="">Create your Lorx account</h2>
                  <p className="sub" data-step-sub="">It takes a minute. Then add Lorx as a remote and push.</p>
                  <p className="banner" data-banner="signup" hidden></p>

                  <form data-step="1" noValidate>
                    <Social id="signup" />
                    <div className="fields" style={{ marginTop: 0, gap: 16 }}>
                      <fieldset style={{ border: 0, padding: 0, margin: 0 }}>
                        <legend className="legend">Account type</legend>
                        <div className="types">
                          <label className="type"><input type="radio" name="type" value="personal" defaultChecked /><b>Personal</b><small>For your own projects</small></label>
                          <label className="type"><input type="radio" name="type" value="team" /><b>Team</b><small>For a team or company</small></label>
                        </div>
                      </fieldset>
                      <div className="row">
                        <label className="f field-wrap">Name<input className="t" id="r-first" autoComplete="name" required /><p className="err">Enter your name.</p></label>
                        <label className="f field-wrap">Username<input className="t" id="r-last" autoComplete="username" placeholder="your-handle" required pattern="[a-z0-9][a-z0-9-]{1,38}" /><p className="err">Use 2–39 lowercase letters, numbers or dashes.</p></label>
                      </div>
                      <label className="f field-wrap" data-company="" hidden>Team name<input className="t" id="r-company" autoComplete="organization" /><p className="err">Enter your team name.</p></label>
                      <label className="f field-wrap">Email<input className="t" id="r-email" type="email" autoComplete="email" placeholder="you@example.com" required /><p className="err">Enter a valid email address.</p></label>
                      <div className="field-wrap">
                        <label className="f">
                          Password
                          <span className="in">
                            <input className="t" id="r-pw" type="password" minLength={8} autoComplete="new-password" required style={{ paddingRight: 46 }} />
                            <button className="eye" type="button" aria-label="Show password" aria-pressed="false" data-eye="r-pw">{EYE}</button>
                          </span>
                        </label>
                        <div className="meter strength" data-s="0" aria-hidden="true"><i></i><i></i><i></i><i></i></div>
                        <p className="hint" id="pw-lbl">Use 8+ characters with a mix of letters, numbers and symbols.</p>
                        <p className="err">Password must be at least 8 characters.</p>
                      </div>
                    </div>
                    <label className="check terms field-wrap">
                      <input type="checkbox" required />
                      <span>I agree to the <a className="link" href="/terms">Terms</a> and <a className="link" href="/privacy">Privacy Policy</a></span>
                      <p className="err">Agree to the Terms and Privacy Policy.</p>
                    </label>
                    <button className="btn" type="submit" style={{ marginTop: 22 }}>Continue <span aria-hidden="true">→</span></button>
                    <p className="alt" style={{ marginTop: 18 }}>Already have an account?<a href="/sign-in">Sign in</a></p>
                  </form>

                  <form data-step="2" noValidate hidden>
                    <div className="plans">
                      <label className="plan">
                        <input type="radio" name="plan" value="free" defaultChecked />
                        <div className="ph"><b>Free</b><span className="tag">Free</span></div>
                        <p>Fast CI with bit, your repositories and change requests.</p>
                      </label>
                      <label className="plan">
                        <input type="radio" name="plan" value="pro" />
                        <div className="ph"><b>Pro</b><span className="tag mute">Coming soon</span></div>
                        <p>Start on Free now, and we’ll tell you the day Pro opens.</p>
                      </label>
                    </div>
                    <p className="meta"><a className="link" href="/pricing">Compare the plans</a></p>
                    <div className="btnrow">
                      <button type="button" className="ghost" data-back="">Back</button>
                      <button className="btn" type="submit">Continue <span aria-hidden="true">→</span></button>
                    </div>
                    <p className="alt">Already have an account?<a href="/sign-in">Sign in</a></p>
                  </form>

                  <form data-step="3" noValidate hidden>
                    <p className="sub" data-verify-copy="" style={{ marginTop: 0 }}>We sent a 6-digit code to <b data-email-echo=""></b>. Enter it below.</p>
                    <div className="otp" data-otp="" role="group" aria-label="6-digit code">
                      {[1, 2, 3, 4, 5, 6].map((n) => (
                        <input key={n} inputMode="numeric" autoComplete={n === 1 ? "one-time-code" : "off"} maxLength={n === 1 ? 6 : 1} pattern="[0-9]*" required aria-label={`Digit ${n}`} />
                      ))}
                    </div>
                    <div className="resend">
                      <span>
                        Didn’t get it? <button type="button" data-resend="" disabled>Resend code</button>
                        <span className="cd" data-timer=""></span>
                      </span>
                      <button type="button" className="lnk" data-change-email="">Change email</button>
                    </div>
                    <div className="note">{NOTE}<span>The code works for 15 minutes. After 5 wrong tries, request a new one.</span></div>
                    <div className="btnrow">
                      <button type="button" className="ghost" data-back="">Back</button>
                      <button className="btn" type="submit">Verify & create account</button>
                    </div>
                  </form>
                </div>

                <div data-done="" hidden role="status">
                  <div className="badge" aria-hidden="true">
                    <svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="#fff" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round"><path d="M5 12.5l4.5 4.5L19 7.5" /></svg>
                  </div>
                  <h2>Welcome to Lorx, <span data-name=""></span>.</h2>
                  <p className="sub">Your <b data-plan-name=""></b> account is ready. Add Lorx as a remote and push your first repository.</p>
                  <div className="code"><span>$</span> bit auth login https://git.lorx.space<br /><span>$</span> bit repo create my-project <em>--push</em></div>
                  <div className="stack">
                    <a className="btn" href="/dashboard">Open your dashboard <span aria-hidden="true">→</span></a>
                    <a className="ghost" href="/docs/get-started/install">Install bit</a>
                  </div>
                </div>
              </div>

              <div data-oauth-view="" hidden>
                <div className="badge provider" aria-hidden="true" data-oauth-badge="">
                  <span data-oauth-github="">{GITHUB}</span>
                  <span data-oauth-google="" hidden>{GOOGLE}</span>
                </div>
                <h2>Choose your username</h2>
                <p className="sub" data-oauth-sub="">Your email is verified. Pick how you’ll appear on Lorx.</p>
                <p className="banner" data-banner="oauth" hidden></p>
                <form className="fields" id="oauth-form" noValidate>
                  <label className="f field-wrap">
                    Username
                    <input className="t" id="oauth-username" autoComplete="username" required pattern="[a-z0-9][a-z0-9-]{1,38}" />
                    <span className="hint hintok" data-oauth-hint="">You can change the suggested username.</span>
                    <p className="err">Use 2–39 lowercase letters, numbers or dashes.</p>
                  </label>
                  <label className="f field-wrap">
                    <span>Name <span style={{ color: "#9a9a93", fontWeight: 400 }}>· optional</span></span>
                    <input className="t" id="oauth-name" autoComplete="name" />
                  </label>
                  <button className="btn" type="submit" style={{ marginTop: 22 }}>Create account <span aria-hidden="true">→</span></button>
                </form>
                <p className="alt">Not you?<a href="/sign-in">Use another account</a></p>
              </div>
            </div>
          </div>
          <div className="legal">
            <span>© 2026 Lorx</span>
            <span>
              <a href="/terms">Terms</a>
              <a href="/privacy">Privacy</a>
              <a href="/docs">Docs</a>
            </span>
          </div>
        </section>
      </main>
      <PageBehaviors page="register" />
    </>
  );
}
