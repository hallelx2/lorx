import type { components } from "@lorx/api";
import { Ico } from "@/module/app/components/Ico";
import { agoPhrase } from "@/module/app/format";
import type { Loaded } from "@/module/app/server/account";
import { SecretsPanel } from "../components/SecretsPanel";
import { AdminsOnly, SettingsPage } from "../components/SettingsPage";
import type { Repo } from "../data.server";
import type { Secrets } from "../settings.server";

type Reaching = Loaded<components["schemas"]["SecretOut"][]>;
type Props = { repo: Repo; secrets: Loaded<Secrets> | null; reaching: Reaching | null; now: number };

export function SecretsView({ repo, secrets, reaching, now }: Props) {
  return (
    <SettingsPage repo={repo} tab="secrets">
      {!secrets ? (
        <AdminsOnly repo={repo} title="Admins manage secrets">
          to add or change one.
        </AdminsOnly>
      ) : !secrets.ok ? (
        <section className="panel">
          <div className="none" data-load-error="">
            <b>Couldn&apos;t load the secrets</b>
            {secrets.message}
            {secrets.requestId ? ` (reference ${secrets.requestId})` : ""}
          </div>
        </section>
      ) : !secrets.data.enabled ? (
        <section className="panel">
          <div className="none">
            <b>This server can&apos;t keep secrets</b>
            It has no key to seal them with. Whoever runs it sets one in lorx.toml.
          </div>
        </section>
      ) : (
        <>
          <SecretsPanel owner={repo.owner.username} repo={repo.name} secrets={secrets.data.items} now={now} />
          {reaching ? <AccountSecrets reaching={reaching} now={now} /> : null}
        </>
      )}
    </SettingsPage>
  );
}

/** The account's own secrets that arrive in this repository's jobs. One that can't be read says so: they still arrive. */
export function AccountSecrets({ reaching, now }: { reaching: Reaching; now: number }) {
  if (reaching.ok && !reaching.data.length) return null;
  return (
    <section className="panel" data-od-id="account-secrets">
      <div className="panel-h">
        <h2>From your account</h2>
        <div className="r">reach this repository&apos;s jobs too</div>
      </div>
      {reaching.ok ? (
        reaching.data.map((s) => (
          <div className="mainrow" key={s.name}>
            <Ico n="lock" />
            <code>{s.name}</code>
            <span className="m">updated {agoPhrase(s.updated_at, now)}</span>
          </div>
        ))
      ) : (
        <div className="none" data-load-error="">
          <b>Couldn&apos;t load your account&apos;s secrets</b>
          {reaching.message}
        </div>
      )}
    </section>
  );
}
