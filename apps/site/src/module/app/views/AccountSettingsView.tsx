// Settings → Account on lorx-server's data. Only what the server can do is here: profile
// editing, notification settings, organisations, sessions and deleting the account have no API
// yet, so the design's Notifications and Organisations sections are left out.
import Link from "next/link";
import type { Me } from "@/lib/session.server";
import { profilePath } from "@/lib/paths";
import type { AccountData } from "../server/account";
import { AccountSections } from "../components/account/AccountSections";
import { KeysPanel } from "../components/account/KeysPanel";
import { SecurityLog } from "../components/account/SecurityLog";
import { SignInMethods } from "../components/account/SignInMethods";
import { StepUpProvider } from "../components/account/StepUp";
import { TokensPanel } from "../components/account/TokensPanel";
import { AppPage, PageHead } from "../components/AppPage";
import { Ico } from "../components/Ico";

export const accountSettingsMeta = { title: "Your account · Lorx", description: "" };

export function AccountSettingsView({ me, data, gitHttps }: { me: Me; data: AccountData; gitHttps: string }) {
  // One clock for the whole render: client leaves start from it, so their first render matches this HTML.
  const now = Date.now();
  const display = me.name || me.username;
  return (
    <AppPage page="settings-account">
      <PageHead
        eyebrow={me.username}
        title="Your account"
        acts={
          <Link href={profilePath(me.username)} className="btn ghost sm">
            View profile
          </Link>
        }
      />
      <StepUpProvider githubSignIn={data.githubSignIn} googleSignIn={data.googleSignIn} identities={me.identities} hasPassword={me.has_password ?? false}>
        <AccountSections
          sections={{
            account: (
              <section className="panel raised" data-od-id="account">
                <div className="panel-h">
                  <Ico n="user" />
                  <h2>Account</h2>
                </div>
                <div className="srow">
                  <span className="av" style={{ width: 28, height: 28 }}>
                    {(display.trim()[0] ?? "?").toUpperCase()}
                  </span>
                  <div>
                    <p className="st1">{display}</p>
                    <p className="st2">{me.username}</p>
                  </div>
                </div>
                {me.emails.map((e) => (
                  <div className="srow" key={e.address}>
                    <Ico n="inbox" />
                    <div>
                      <p className="st1">{e.address}</p>
                      <p className="st2">{e.primary ? "Your primary address" : "Also on the account"}. Commits with it count as yours once it is verified.</p>
                    </div>
                    <span className={e.verified ? "pill cached" : "pill"}>{e.verified ? "verified" : "not verified"}</span>
                  </div>
                ))}
              </section>
            ),
            tokens: (
              <>
                <TokensPanel tokens={data.tokens} scopeRepos={data.scopeRepos} gitHttps={gitHttps} now={now} />
                <KeysPanel keys={data.keys} now={now} />
              </>
            ),
            security: (
              <>
                <section className="panel raised" data-sign-in-methods="">
                  <div className="panel-h">
                    <Ico n="shield" />
                    <h2>How you sign in</h2>
                  </div>
                  <SignInMethods hasPassword={me.has_password ?? false} identities={data.identities} githubSignIn={data.githubSignIn} googleSignIn={data.googleSignIn} now={now} />
                </section>
                <section className="panel" data-security-log="">
                  <div className="panel-h">
                    <h2>Recent activity</h2>
                  </div>
                  <SecurityLog events={data.events} now={now} />
                </section>
              </>
            ),
          }}
        />
      </StepUpProvider>
    </AppPage>
  );
}
