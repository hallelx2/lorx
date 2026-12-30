// Settings → Account on lorx-server's data (src/app/(app)/settings/account/page.tsx loads it).
// The markup and classes are the design's (design-source/site/settings-account.html, whose CSS
// is ../styles/settings-account); the interactive parts are client leaves under
// ../components/account. Where the design shows something the server cannot do yet (profile
// editing, preferences, notifications, sessions, passkeys and two-factor, deleting the
// account), the section says so plainly rather than showing the design's examples.

import Link from "next/link";
import css from "../styles/settings-account";
import { AppPageBehaviors } from "../behaviors/AppPageBehaviors";
import type { Me } from "@/lib/session.server";
import type { AccountData } from "../server/account";
import { AccountSections } from "../components/account/AccountSections";
import { StepUpProvider } from "../components/account/StepUp";
import { TokensPanel } from "../components/account/TokensPanel";
import { KeysPanel } from "../components/account/KeysPanel";
import { SignInMethods } from "../components/account/SignInMethods";
import { SecurityLog } from "../components/account/SecurityLog";
import { ThemeChoice } from "../components/account/ThemeChoice";

export const accountSettingsMeta = { title: "Your settings · Lorx", description: "" };

/** The account's initial, standing in for a photo: the API has no avatars yet. */
function Initial({ name, size }: { name: string; size: number }) {
  return (
    <span
      aria-hidden="true"
      style={{
        width: size,
        height: size,
        flex: "none",
        borderRadius: "50%",
        display: "grid",
        placeItems: "center",
        background: "var(--tint-2)",
        color: "var(--ink-2)",
        font: `700 ${Math.round(size * 0.42)}px var(--font)`,
        boxShadow: size > 60 ? "0 0 0 1px var(--line)" : undefined,
      }}
    >
      {(name.trim()[0] ?? "?").toUpperCase()}
    </span>
  );
}

/** A part of the design the server does not support yet, said plainly. */
function NotYet({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div className="empty" data-unavailable="">
      <b>{title}</b>
      {children}
    </div>
  );
}

function Head({ title, text }: { title: string; text: string }) {
  return (
    <div className="ph">
      <div>
        <h1>{title}</h1>
        <p>{text}</p>
      </div>
    </div>
  );
}

const SOON: [icon: string, title: string, text: string][] = [
  ["d-key", "Passkeys", "Sign in and confirm risky actions with Touch ID, Windows Hello or your phone."],
  ["d-clock", "Authenticator app", "One-time codes as a second step when you sign in."],
  ["i-doc", "Recovery codes", "Codes that each work once if you lose your other ways in."],
];

export function AccountSettingsView({ me, data, gitHttps }: { me: Me; data: AccountData; gitHttps: string }) {
  const display = me.name || me.username;
  // One clock for the whole render: client leaves start from it, so their first render matches this HTML.
  const now = Date.now();
  const others = me.emails.filter((e) => !e.primary);
  const primary = me.emails.find((e) => e.primary);
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css }} />
      <main id="main" className="wrap page">
        <div className="acct-h" data-od-id="account-header">
          <Initial name={display} size={48} />
          <div>
            <b>{display}</b>
            <span>{me.username} · your personal account</span>
          </div>
          <Link href="/profile" className="btn btn-ghost btn-s r">
            View profile
          </Link>
        </div>

        <StepUpProvider githubSignIn={data.githubSignIn} googleSignIn={data.googleSignIn} identities={me.identities} hasPassword={me.has_password ?? false}>
          <AccountSections
            sections={{
              profile: (
                <>
                  <Head title="Profile" text="What people see on your profile and next to your work." />
                  <section className="box">
                    <div className="pform">
                      <div className="fields">
                        <div className="two">
                          <div className="field">
                            <label htmlFor="pf-n">Name</label>
                            <input id="pf-n" className="inp" value={me.name} disabled readOnly />
                          </div>
                          <div className="field">
                            <label htmlFor="pf-u">Username</label>
                            <input id="pf-u" className="inp mono" value={me.username} disabled readOnly />
                          </div>
                        </div>
                        <div className="field">
                          <label htmlFor="pf-e">Email</label>
                          <input id="pf-e" className="inp" value={primary?.address ?? me.email ?? ""} disabled readOnly />
                          <span className="hint">
                            {primary ? (primary.verified ? "Your primary address, verified." : "Your primary address. Not verified yet.") : "No email address on the account."}
                            {others.length ? ` Also on the account: ${others.map((e) => `${e.address}${e.verified ? "" : " (not verified)"}`).join(", ")}.` : ""}
                          </span>
                        </div>
                        <p className="muted" style={{ fontSize: 13.5 }} data-unavailable="">
                          Editing your profile is not available yet: name, username, bio, location, time zone, website, email addresses and the email on your commits
                          all arrive with the profile API.
                        </p>
                      </div>
                      <div className="avatar-edit">
                        <Initial name={display} size={150} />
                        <span className="muted" style={{ fontSize: 12.5 }}>
                          Photos are not available yet.
                        </span>
                      </div>
                    </div>
                  </section>
                </>
              ),
              appearance: (
                <>
                  <Head title="Appearance" text="Kept in this browser for now. Saving it to your account, so it follows you to every device, is not available yet." />
                  <section className="box">
                    <div className="box-h">Theme</div>
                    <div className="box-b">
                      <ThemeChoice />
                    </div>
                  </section>
                  <section className="box">
                    <NotYet title="More display settings are not available yet">
                      How diffs open, tab width in code, compact lists and reduced motion arrive with account preferences.
                    </NotYet>
                  </section>
                </>
              ),
              notifications: (
                <>
                  <Head title="Notifications" text="Choose where each kind of update reaches you. The inbox always keeps a copy." />
                  <section className="box">
                    <NotYet title="Notification settings are not available yet">
                      Choosing email or phone per kind of update, and quiet hours, arrive with notification preferences on the server.
                    </NotYet>
                  </section>
                </>
              ),
              keys: <KeysPanel keys={data.keys} now={now} />,
              tokens: <TokensPanel tokens={data.tokens} scopeRepos={data.scopeRepos} gitHttps={gitHttps} now={now} />,
              security: (
                <>
                  <Head title="Security and sessions" text="How you sign in, and what has happened on your account." />
                  <section className="box rows" data-sign-in-methods="">
                    <SignInMethods hasPassword={me.has_password ?? false} identities={data.identities} githubSignIn={data.githubSignIn} googleSignIn={data.googleSignIn} now={now} />
                    {SOON.map(([icon, title, text]) => {
                      const on = (title === "Passkeys" && me.second_factors.includes("passkey")) || (title === "Authenticator app" && me.second_factors.includes("totp"));
                      return (
                        <div className="sec-card" key={title} data-unavailable="">
                          <span className="ic">
                            <svg aria-hidden="true">
                              <use href={`#${icon}`} />
                            </svg>
                          </span>
                          <div>
                            <b>{title}</b>
                            <small>{text}</small>
                          </div>
                          <div>{on ? <span className="on-t">On</span> : <span className="muted" style={{ fontSize: 12.5 }}>Not available yet</span>}</div>
                        </div>
                      );
                    })}
                  </section>
                  <section className="box">
                    <div className="box-h">Signed in</div>
                    <NotYet title="Your sessions are not listed yet">
                      Seeing where you are signed in, and signing out other browsers and devices, is not available yet. Resetting your password signs out every
                      session.
                    </NotYet>
                  </section>
                  <section className="box" data-security-log="">
                    <div className="box-h">Recent activity</div>
                    <div className="rows">
                      <SecurityLog events={data.events} now={now} />
                    </div>
                  </section>
                  <section className="box" style={{ boxShadow: "inset 0 0 0 1px color-mix(in srgb,var(--bad) 35%,var(--line))" }}>
                    <div className="set-row">
                      <div>
                        <b>Delete your account</b>
                        <span className="d">Not available yet. Your repositories would go too, unless you transfer them first.</span>
                      </div>
                      <button className="btn btn-danger btn-xs" disabled>
                        Delete account
                      </button>
                    </div>
                  </section>
                </>
              ),
            }}
          />
        </StepUpProvider>
      </main>
      <AppPageBehaviors page="settings-account" body={{ nav: "" }} />
    </>
  );
}
