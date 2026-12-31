// /settings/integrations/github: connect GitHub in three states: link the account, install the
// app, then choose what runs on Lorx.
import Link from "next/link";
import type { Me } from "@/lib/session.server";
import { connectGithubPath, githubInstallPath } from "@/lib/paths";
import { StepUpProvider } from "../components/account/StepUp";
import { AppPage, PageHead } from "../components/AppPage";
import { GithubFlowArt } from "../components/Art";
import { GithubRepoRow, LinkGithubButton } from "../components/GithubConnect";
import { Ico } from "../components/Ico";
import type { GithubConnect } from "../server/github";

/** Why GitHub's round trip did not finish, by the code the server sends back. */
const ERRORS: Record<string, string> = {
  github_state: "That GitHub page was open too long, was already used, or was opened from another sign-in. Press Connect GitHub to start again.",
  github_no_access: "Your GitHub account doesn\u2019t administer a repository in that installation. Ask an admin there, or choose another account.",
  github_unreachable: "GitHub didn\u2019t answer. Try again in a moment.",
  github_not_linked: "Link your GitHub account first, so Lorx knows which repositories are yours.",
  github_too_many: "Too many tries in a short time. Wait ten minutes and try again.",
  github_denied: "You cancelled on GitHub. Nothing was changed.",
  github_linked_elsewhere: "That GitHub account is already linked to another Lorx account.",
  github_session_changed: "You signed in again while GitHub was open. Try once more.",
};

const href = (installation: number, into?: string, page = 1) =>
  `${connectGithubPath()}?${new URLSearchParams({ installation: String(installation), ...(into ? { into } : {}), ...(page > 1 ? { page: String(page) } : {}) })}`;

export function GithubConnectView({ data, me, error, requested, checking, into }: { data: GithubConnect; me: Me; error?: string; requested: boolean; checking: boolean; into?: string }) {
  return (
    <AppPage page="integrations">
      <PageHead title="Connect GitHub" sub="Your code stays on GitHub. Pushes and pull requests run on Lorx and report back as checks." />
      {error ? (
        <div className="note bad" role="alert" style={{ marginBottom: 14 }}>
          <Ico n="warn" />
          <div>{ERRORS[error] ?? "GitHub didn\u2019t finish connecting. Try again."}</div>
        </div>
      ) : requested ? (
        <div className="note" role="status" style={{ marginBottom: 14 }}>
          <Ico n="github" />
          <div>
            <b>Waiting for approval.</b> An owner of that organisation has to accept the app on GitHub. Then come back and press Connect GitHub again.
          </div>
        </div>
      ) : checking ? (
        <div className="note" role="status" style={{ marginBottom: 14 }}>
          <Ico n="github" />
          <div>
            <b>Still checking with GitHub.</b> That account has many repositories. Reload in a minute; if it isn&apos;t listed then, press Connect GitHub again.
          </div>
        </div>
      ) : null}
      {into ? (
        <p className="muted" style={{ marginBottom: 14 }}>
          Choose the GitHub repository that <b>{into}</b> should run. <Link href={connectGithubPath()}>Make a new Lorx repository instead</Link>
        </p>
      ) : null}
      <Body data={data} me={me} into={into} />
    </AppPage>
  );
}

function Step({ title, text, children }: { title: string; text: string; children?: React.ReactNode }) {
  return (
    <section className="panel grid-bg empty-art" data-od-id="github-connect">
      <div className="art">
        <GithubFlowArt />
      </div>
      <div>
        <h2>{title}</h2>
        <p>{text}</p>
        {children ? <div className="acts">{children}</div> : null}
      </div>
    </section>
  );
}

/** GitHub's own page: a full navigation, so a plain link and not a prefetched one. */
function InstallLink({ children, className, into }: { children: React.ReactNode; className: string; into?: string }) {
  return (
    <a className={className} href={githubInstallPath(into)}>
      <Ico n="github" />
      {children}
    </a>
  );
}

function Body({ data, me, into }: { data: GithubConnect; me: Me; into?: string }) {
  if (!data.on) return <Step title="Not set up on this server" text="This Lorx server has no GitHub App. Its administrator can add one." />;
  const { providers, installations, chosen, repos, page } = data;
  if (!installations.ok) return <Step title={"Couldn\u2019t load your GitHub connection"} text={`${installations.message}${installations.requestId ? ` (reference ${installations.requestId})` : ""}`} />;
  const { github_login: login, items } = installations.data;
  if (!login) {
    if (!providers.ok) return <Step title={"Couldn\u2019t load GitHub sign-in"} text={`${providers.message}${providers.requestId ? ` (reference ${providers.requestId})` : ""}`} />;
    const signIn = providers.data;
    return (
      <Step title="First, link your GitHub account" text={signIn.github ? "Lorx uses it to check which repositories you administer. It never writes to your code." : "This server doesn\u2019t offer GitHub sign-in, so an account can\u2019t be linked. Ask its administrator."}>
        {signIn.github ? (
          <StepUpProvider githubSignIn={signIn.github} googleSignIn={signIn.google} identities={me.identities} hasPassword={me.has_password ?? false}>
            <LinkGithubButton into={into} />
          </StepUpProvider>
        ) : null}
      </Step>
    );
  }
  if (!chosen)
    return (
      <Step title="Choose repositories on GitHub" text={`GitHub asks which of @${login}\u2019s repositories Lorx may read, then brings you back here.`}>
        <InstallLink className="btn pri" into={into}>Connect GitHub</InstallLink>
      </Step>
    );
  return (
    <section className="panel" data-od-id="github-repos">
      <div className="panel-h">
        <Ico n="github" />
        <h2>{chosen.account}</h2>
        <div className="r">
          <InstallLink className="btn ghost sm" into={into}>Add account or repositories</InstallLink>
        </div>
      </div>
      {items.length > 1 ? (
        <nav className="seg" aria-label="GitHub account" style={{ margin: "14px 18px 4px", flexWrap: "wrap" }}>
          {items.map((i) => (
            <Link key={i.installation_id} className={i === chosen ? "on" : undefined} aria-current={i === chosen ? "true" : undefined} href={href(i.installation_id, into)}>
              {i.account}
            </Link>
          ))}
        </nav>
      ) : null}
      {chosen.suspended ? (
        <div className="none">
          <b>Lorx is suspended on {chosen.account}</b>
          Unsuspend it in that account&apos;s settings on GitHub, and runs start again.
        </div>
      ) : !repos?.ok ? (
        <div className="none" role="alert">
          <b>Couldn&apos;t list the repositories</b>
          {repos?.message}
        </div>
      ) : (
        <>
          {repos.data.items.map((r) => (
            <GithubRepoRow key={r.full_name} repo={r} installation={chosen.installation_id} into={into} />
          ))}
          {repos.data.items.length ? null : (
            <div className="none">
              <b>{repos.data.next_page || page > 1 ? "None on this page" : "No repositories here yet"}</b>
              {repos.data.next_page ? "You don\u2019t administer the ones on this page. Look at the next." : "Only repositories you administer on GitHub are listed. Press Add account or repositories to allow more."}
            </div>
          )}
          {page > 1 || repos.data.next_page ? (
            <div className="panel-f">
              {page > 1 ? (
                <Link className="btn ghost sm" href={href(chosen.installation_id, into, page - 1)}>
                  Previous
                </Link>
              ) : null}
              {repos.data.next_page ? (
                <Link className="btn ghost sm" href={href(chosen.installation_id, into, repos.data.next_page)}>
                  Next
                </Link>
              ) : null}
            </div>
          ) : null}
        </>
      )}
    </section>
  );
}
