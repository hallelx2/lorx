// The dashboard on lorx-server's data (design: design-source/site/dashboard.html, same markup and
// classes). Hand-written, not generated: the design's markup is kept and its sample content
// replaced by the signed-in account's repositories, pushes, the repositories most recently
// committed to and the account's activity (HAL-1597). Sections the API cannot fill yet
// (the inbox, CI and agent activity, cycles, agent sessions, runners, teams) say so plainly.
// Filtering, "Show all", the greeting and the feed tabs are wired in behaviors/wired/dashboard.ts.
import Link from "next/link";
import css from "../styles/dashboard";
import { AppPageBehaviors } from "../behaviors/AppPageBehaviors";
import { Monogram } from "../components/Monogram";
import { ago, agoPhrase, exact, plural } from "../format";
import { pushVerb, shortRef, type Push, type PushGroup, type RepoWithPush } from "../server/repos";
import type { Activity, Contributions } from "../server/activity";
import { ActivityFeed, activityCss } from "../components/ActivityFeed";
import { commitPath, newRepoPath, profilePath, repoPath, treePath } from "@/lib/paths";

export const liveDashboardMeta = { title: "Dashboard · Lorx", description: "" };

/** Rows the rail shows before "Show all". */
export const RAIL_ROWS = 7;

/** Styles the design has no class for: the plain "not available yet" notes and the empty state. */
const liveCss = String.raw`
  .na { font-size: 13.5px; line-height: 1.5; color: var(--muted); }
  .box .na { padding: 22px 20px; }
  .row .t b a:hover { text-decoration: underline; text-underline-offset: 3px; }
  .row .br { font: 500 12px var(--mono); color: var(--muted); padding: 3px 8px; border-radius: 999px; box-shadow: inset 0 0 0 1px var(--line); white-space: nowrap; }
  .row .vis { font-size: 12px; color: var(--muted); white-space: nowrap; }
  .start { display: grid; gap: 16px; padding: 22px 20px; }
  .start h3 { font-size: 15px; font-weight: 650; }
  .start p { font-size: 14px; color: var(--muted); line-height: 1.55; }
  .start ol { display: grid; grid-template-columns: minmax(0, 1fr); gap: 14px; padding-left: 20px; font-size: 14px; }
  .start, .start li { min-width: 0; }
  .start ol li::marker { color: var(--muted); font-weight: 600; }
  .start .cmdline { margin-top: 8px; }
  .ev .commits code a:hover { text-decoration: underline; }
  .top-repos { display: grid; gap: 2px; }
  .top-repos .repo .n { margin-left: auto; font: 500 11.5px var(--mono); color: var(--muted); flex: none; }
  [data-feed] > [data-f="mine"] { border-radius: var(--r-lg, 14px); box-shadow: 0 0 0 1px var(--line); background: var(--surface); }
`;

function RepoRow({ r, now }: { r: RepoWithPush; now: number }) {
  const priv = r.visibility === "private";
  return (
    <div className="row">
      <svg>
        <use href={priv ? "#d-lock" : "#i-repo"}></use>
      </svg>
      <div className="t">
        <b>
          <Link href={repoPath(r.owner.username, r.name)}>{r.full_name}</Link>
        </b>
        <span>{r.description || (r.empty ? "Empty. Push to it to get started." : "No description")}</span>
      </div>
      {r.lastPush ? (
        <time dateTime={r.lastPush.at} title={`Last push ${exact(r.lastPush.at)}`}>
          {`pushed ${agoPhrase(r.lastPush.at, now)}`}
        </time>
      ) : (
        <time dateTime={r.created_at} title={`Created ${exact(r.created_at)}`}>
          {r.empty ? "no pushes yet" : `created ${agoPhrase(r.created_at, now)}`}
        </time>
      )}
      <div className="acts">
        <span className="vis">{priv ? "Private" : "Public"}</span>
        <Link className="br" href={treePath(r.owner.username, r.name, r.default_branch)} title="Default branch">
          {r.default_branch}
        </Link>
      </div>
    </div>
  );
}

/** Where an update's ref points now, linked; a deleted ref is just its name. */
function RefLink({ p }: { p: Push }) {
  const ref = shortRef(p.ref);
  return /^0+$/.test(p.after) ? <b>{ref}</b> : <Link href={treePath(p.owner, p.name, ref)}>{ref}</Link>;
}

function PushEvent({ g, now, hidden }: { g: PushGroup; now: number; hidden?: boolean }) {
  const one = g.updates.length === 1 ? g.updates[0] : null;
  const tagsOnly = g.updates.every((u) => u.ref.startsWith("refs/tags/"));
  return (
    <article className="ev" data-f="pushes" hidden={hidden}>
      <div className="ev-av">
        <span className="sys">
          <svg>
            <use href={tagsOnly ? "#d-tag" : "#i-commit"}></use>
          </svg>
        </span>
      </div>
      <div>
        <p className="ev-line">
          {g.pusher ? <Link href={profilePath(g.pusher)}>{g.pusher}</Link> : <b>Someone</b>}
          {one ? (
            <>
              {` ${pushVerb(one)} `}
              <RefLink p={one} />
            </>
          ) : (
            ` pushed ${g.updates.length} ${tagsOnly ? "tags" : "refs"}`
          )}
          {" in "}
          <Link href={repoPath(g.owner, g.name)}>{g.repo}</Link>
          <time dateTime={g.at} title={exact(g.at)}>
            {ago(g.at, now)}
          </time>
        </p>
        <div className="commits">
          {g.updates.map((u) => (
            <div key={u.ref}>
              {/^0+$/.test(u.after) ? (
                <code>{"deleted"}</code>
              ) : (
                <code>
                  <Link href={commitPath(u.owner, u.name, u.after)}>{u.after.slice(0, 7)}</Link>
                </code>
              )}
              {one ? (u.forced ? "is the new tip; the previous history was replaced" : "is the new tip") : <span>{`${pushVerb(u)} `}<RefLink p={u} /></span>}
            </div>
          ))}
        </div>
      </div>
    </article>
  );
}

function NotYet({ what }: { what: string }) {
  return <p className="na">{`Not available yet. ${what}`}</p>;
}

export function LiveDashboardView({
  username,
  repos,
  pushes,
  contributions,
  activity,
  gitOrigin,
  now,
}: {
  username: string;
  repos: RepoWithPush[];
  pushes: PushGroup[];
  contributions: Contributions | null;
  activity: Activity | null;
  gitOrigin: string;
  now: number;
}) {
  const top = (contributions?.repos ?? []).slice(0, 5);
  const mine = activity?.items ?? [];
  const remote = `${gitOrigin}/${username}/<name>.git`;
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css + liveCss + activityCss }} />
      <main className="shell" id="main">
        <aside className="rail" aria-label="Your repositories" data-od-id="left-rail">
          <div className="who">
            <Monogram name={username} size={40} />
            <div>
              <b>
                <Link href={profilePath(username)}>{username}</Link>
              </b>
              <span>{"Personal account"}</span>
            </div>
          </div>

          {top.length > 0 && (
            <section data-od-id="top-repos">
              <div className="sec-t">{"Top repositories"}</div>
              <div className="top-repos" data-top-repos="">
                {top.map((r) => (
                  <Link
                    key={r.full_name}
                    href={repoPath(r.owner, r.name)}
                    className="repo"
                    title={`${plural(r.commits, "commit", "commits")} this year, the last ${agoPhrase(r.last_commit_at, now)}`}
                  >
                    <Monogram name={r.owner} size={20} radius="6px" className="av" />
                    <span className="nm">
                      <span>{`${r.owner}/`}</span>
                      {r.name}
                    </span>
                    {r.visibility === "private" && (
                      <svg className="lock" aria-label="Private">
                        <use href="#d-lock"></use>
                      </svg>
                    )}
                    <span className="n">{ago(r.last_commit_at, now)}</span>
                  </Link>
                ))}
              </div>
            </section>
          )}

          <section data-od-id="repo-list">
            <div className="sec-t">
              {"Repositories "}
              <span className="count" data-repo-count="">
                {repos.length}
              </span>
              <Link href={newRepoPath()} className="more">
                {"New"}
              </Link>
            </div>
            {repos.length > 0 && (
              <div className="filter">
                <svg>
                  <use href="#i-search"></use>
                </svg>
                <label htmlFor="rf" className="sr-only">
                  {"Find a repository"}
                </label>
                <input id="rf" placeholder="Find a repository" autoComplete="off" />
              </div>
            )}
            <div className="repos" data-repos="">
              {repos.map((r, i) => (
                <Link key={r.id} href={repoPath(r.owner.username, r.name)} className="repo" data-name={r.full_name.toLowerCase()} hidden={i >= RAIL_ROWS}>
                  <Monogram name={r.owner.username} size={20} radius="6px" className="av" />
                  <span className="nm">
                    <span>{`${r.owner.username}/`}</span>
                    {r.name}
                  </span>
                  {r.visibility === "private" && (
                    <svg className="lock" aria-label="Private">
                      <use href="#d-lock"></use>
                    </svg>
                  )}
                </Link>
              ))}
            </div>
            <p className="no-repos" data-no-repos="" style={repos.length ? undefined : { display: "block" }}>
              {repos.length ? "No repository matches." : "None yet."}
            </p>
            {repos.length > RAIL_ROWS && (
              <button className="show-all" data-show-all="" data-total={repos.length}>
                {`Show all ${repos.length}`}
              </button>
            )}
          </section>

          <section>
            <div className="sec-t">{"Teams"}</div>
            <NotYet what="Teams arrive with organisations." />
          </section>

          <section className="bit-note">
            <b>{"Work from the terminal"}</b>
            <p>{"bit is git with Lorx built in. Run CI and review before you push."}</p>
            <div className="cmdline">
              <span>{"curl -fsSL https://bit.lorx.space/install.sh | sh"}</span>
              <button data-copy="curl -fsSL https://bit.lorx.space/install.sh | sh" aria-label="Copy install command">
                <svg>
                  <use href="#d-copy"></use>
                </svg>
              </button>
            </div>
          </section>
        </aside>

        <section aria-label="Activity" data-od-id="centre">
          <div className="greet">
            <h1 data-greet="" data-name={username}>{`Hello, ${username}`}</h1>
            <p data-greet-sub="">
              {repos.length
                ? `${plural(repos.length, "repository", "repositories")}${pushes.length ? `, last pushed ${agoPhrase(pushes[0].at, now)}` : ""}.`
                : "Welcome to Lorx. Create a repository and push your code to get started."}
            </p>
          </div>

          <div className="box" data-od-id="your-repos">
            <div className="box-h">
              {"Your repositories "}
              <span className="count">{repos.length}</span>
              <Link href={profilePath(username)} className="more">
                {"Your profile"}
              </Link>
            </div>
            {repos.length ? (
              <div className="inbox" data-repo-rows="">
                {repos.map((r) => (
                  <RepoRow key={r.id} r={r} now={now} />
                ))}
              </div>
            ) : (
              <div className="start" data-empty-start="">
                <h3>{"You don't have any repositories yet"}</h3>
                <p>
                  {"Lorx is plain git. Create a repository, then push to it from any git client. Over HTTPS, sign in with your username and an "}
                  <Link href="/settings/account#tokens" style={{ textDecoration: "underline", textUnderlineOffset: "3px" }}>
                    {"access token"}
                  </Link>
                  {" as the password."}
                </p>
                <ol>
                  <li>
                    <Link href={newRepoPath()} className="btn btn-dark btn-xs">
                      {"Create a repository"}
                    </Link>
                  </li>
                  <li>
                    {"Push a project you already have (every branch and tag):"}
                    <div className="cmdline">
                      <span>{`git remote add lorx ${remote}`}</span>
                      <button data-copy={`git remote add lorx ${remote}`} aria-label="Copy the remote command">
                        <svg>
                          <use href="#d-copy"></use>
                        </svg>
                      </button>
                    </div>
                    <div className="cmdline">
                      <span>{"git push --mirror lorx"}</span>
                      <button data-copy="git push --mirror lorx" aria-label="Copy the push command">
                        <svg>
                          <use href="#d-copy"></use>
                        </svg>
                      </button>
                    </div>
                  </li>
                </ol>
              </div>
            )}
          </div>

          <div className="box" data-od-id="needs-you">
            <div className="box-h">{"Needs you"}</div>
            <NotYet what="Review requests, failing runs and agent approvals will collect here once Lorx has notifications." />
          </div>

          <div className="feed-head">
            <h2>{"Activity"}</h2>
            <div className="ftabs" role="tablist" aria-label="Filter activity" data-feed-tabs="">
              <button role="tab" aria-selected="true" data-f="mine">
                {"Your activity"}
              </button>
              <button role="tab" aria-selected="false" data-f="pushes">
                {"Pushes"}
              </button>
              <button role="tab" aria-selected="false" data-f="ci">
                {"CI and review"}
              </button>
              <button role="tab" aria-selected="false" data-f="agents">
                {"Agents"}
              </button>
            </div>
          </div>
          <div className="feed" id="feed" data-feed="" data-od-id="activity-feed">
            {mine.length > 0 && (
              <div data-f="mine">
                <ActivityFeed items={mine} now={now} />
              </div>
            )}
            {pushes.map((p) => (
              <PushEvent key={p.pushId} g={p} now={now} hidden />
            ))}
          </div>
          <p className="feed-empty" data-feed-empty="" data-for="mine" style={mine.length ? undefined : { display: "block" }}>
            {activity
              ? "Nothing yet. Commits you push to a repository's default branch, change requests and reviews show here. Commits count when their author email is one of your verified emails."
              : "Your activity could not be loaded just now. Reload to try again."}
          </p>
          <p className="feed-empty" data-feed-empty="" data-for="pushes">
            {repos.length ? "No pushes yet." : "Pushes to your repositories will show here."}
          </p>
          <p className="feed-empty" data-feed-empty="" data-for="ci">
            {"Not available yet. CI runs and lorx review findings will show here once their activity reaches the API."}
          </p>
          <p className="feed-empty" data-feed-empty="" data-for="agents">
            {"Not available yet. Agent sessions will show here once Lorx runs them."}
          </p>
        </section>

        <aside className="rail rail-right" aria-label="Your work" data-od-id="right-rail">
          <section data-od-id="cycle">
            <div className="sec-t">{"Cycle"}</div>
            <NotYet what="Cycles and issues arrive with Lorx Projects." />
          </section>
          <section data-od-id="agents">
            <div className="sec-t">{"Agent sessions"}</div>
            <NotYet what="Agent sessions arrive with the agents API." />
          </section>
          <section data-od-id="runners">
            <div className="sec-t">{"Runners"}</div>
            <NotYet what="Runners arrive with Lorx Actions." />
          </section>
        </aside>
      </main>
      <AppPageBehaviors page="dashboard" body={{ nav: "dashboard" }} />
    </>
  );
}
