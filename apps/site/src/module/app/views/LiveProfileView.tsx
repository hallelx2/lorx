// An account's page, /{owner}, on lorx-server's data (design: design-source/site/profile.html,
// same markup and classes). It lists the account's repositories as the viewer may see them:
// public ones, plus private ones when the account is the viewer's own; the repositories most
// recently committed to, a year's contribution calendar and the activity feed (HAL-1597). Parts
// the API has no data for yet (bio, followers, stars) say so instead of showing the design's
// sample. The tabs are the shell's [data-utabs] behaviour.
import Link from "next/link";
import css from "../styles/profile";
import { AppPageBehaviors } from "../behaviors/AppPageBehaviors";
import { agoPhrase, exact, plural } from "../format";
import type { RepoWithPush } from "../server/repos";
import type { Activity, Contributions } from "../server/activity";
import { ContributionCalendar, calendarCss } from "../components/ContributionCalendar";
import { ActivityFeed, activityCss } from "../components/ActivityFeed";
import { newRepoPath, repoPath } from "@/lib/paths";

const liveCss = String.raw`
  .me-card .pf-av { width: 100%; max-width: 260px; aspect-ratio: 1; border-radius: 50%; display: grid; place-items: center; background: var(--tint-2); color: var(--ink-2); font: 650 96px var(--font); box-shadow: 0 0 0 1px var(--line); }
  .na { font-size: 14px; line-height: 1.55; color: var(--muted); }
  .me-card .na { margin-top: 14px; font-size: 13.5px; }
  .box .na { padding: 22px 20px; }
  .pin .m .pv { font-family: var(--mono); font-size: 12px; }
  @media (max-width: 980px) { .me-card .pf-av { max-width: 120px; font-size: 44px; } }
`;

/** Where a repository stands in the account's contributions: commits this year, and the last. */
type Committed = { commits: number; last: string };

function RepoCard({ r, now, committed }: { r: RepoWithPush; now: number; committed?: Committed }) {
  const priv = r.visibility === "private";
  return (
    <Link className="pin" href={repoPath(r.owner.username, r.name)}>
      <span className="t">
        <svg>
          <use href={priv ? "#d-lock" : "#i-repo"}></use>
        </svg>
        {r.full_name}
      </span>
      <p>{r.description || (r.empty ? "Empty. Nothing has been pushed yet." : "No description")}</p>
      <span className="m">
        <span>{priv ? "Private" : "Public"}</span>
        <span className="pv" title="Default branch">
          <svg>
            <use href="#i-branch"></use>
          </svg>
          {r.default_branch}
        </span>
        {committed ? (
          <span title={`Last commit ${exact(committed.last)}`}>{`${plural(committed.commits, "commit", "commits")} this year, last ${agoPhrase(committed.last, now)}`}</span>
        ) : r.lastPush ? (
          <span title={exact(r.lastPush.at)}>{`Pushed ${agoPhrase(r.lastPush.at, now)}`}</span>
        ) : (
          <span title={exact(r.created_at)}>{r.empty ? "No pushes yet" : `Created ${agoPhrase(r.created_at, now)}`}</span>
        )}
      </span>
    </Link>
  );
}

export function LiveProfileView({
  username,
  name,
  isMe,
  repos,
  contributions,
  activity,
  now,
}: {
  username: string;
  name: string | null;
  isMe: boolean;
  repos: RepoWithPush[];
  contributions: Contributions | null;
  activity: Activity | null;
  now: number;
}) {
  // The repositories most recently committed to, as GitHub's profile leads with; the newest
  // ones when there is no commit history to go by.
  const byName = new Map(repos.map((r) => [r.full_name.toLowerCase(), r]));
  const top = (contributions?.repos ?? [])
    .map((c) => ({ r: byName.get(c.full_name.toLowerCase()), committed: { commits: c.commits, last: c.last_commit_at } }))
    .filter((x): x is { r: RepoWithPush; committed: Committed } => !!x.r)
    .slice(0, 4);
  const recent = top.length ? top : repos.slice(0, 4).map((r) => ({ r, committed: undefined }));
  const empty = isMe ? (
    <p className="na">
      {"You don't have any repositories yet. "}
      <Link href={newRepoPath()} style={{ textDecoration: "underline", textUnderlineOffset: "3px", color: "var(--fg)" }}>
        {"Create one"}
      </Link>
      {"."}
    </p>
  ) : (
    <p className="na">{`${username} has no public repositories.`}</p>
  );
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css + liveCss + calendarCss + activityCss }} />
      <main id="main" className="wrap page">
        <div className="pf">
          <aside className="me-card" data-od-id="profile-card">
            <span className="pf-av" aria-hidden="true">
              {username[0]?.toUpperCase()}
            </span>
            <h1>{name || username}</h1>
            {name && name !== username && <div className="h">{username}</div>}
            <p className="na">{"Bio, links and followers are not available yet."}</p>
            {isMe && (
              <Link href="/settings/account" className="btn btn-ghost btn-s" style={{ width: "100%", marginTop: "16px" }}>
                {"Account settings"}
              </Link>
            )}
          </aside>

          <div style={{ minWidth: "0" }}>
            <div className="utabs" role="tablist" data-utabs="" style={{ marginBottom: "22px" }}>
              <button role="tab" aria-selected="true" aria-controls="p-over" data-hash="overview">
                <svg>
                  <use href="#i-doc"></use>
                </svg>
                {"Overview"}
              </button>
              <button role="tab" aria-selected="false" aria-controls="p-repos" data-hash="repositories">
                <svg>
                  <use href="#i-repo"></use>
                </svg>
                {"Repositories "}
                <span className="n">{repos.length}</span>
              </button>
              <button role="tab" aria-selected="false" aria-controls="p-stars" data-hash="stars">
                <svg>
                  <use href="#i-star"></use>
                </svg>
                {"Stars"}
              </button>
            </div>

            <section id="p-over" data-od-id="profile-overview">
              <div className="sec-t">{top.length ? "Top repositories" : "Recent repositories"}</div>
              {recent.length ? (
                <div className="pins" data-pins="">
                  {recent.map(({ r, committed }) => (
                    <RepoCard key={r.id} r={r} now={now} committed={committed} />
                  ))}
                </div>
              ) : (
                empty
              )}

              <section className="box" style={{ marginTop: "28px" }} data-od-id="contributions">
                {contributions ? (
                  <ContributionCalendar data={contributions} subject={isMe ? "you" : username} />
                ) : (
                  <>
                    <div className="box-h">{"Contributions"}</div>
                    <p className="na">{"Contributions could not be loaded just now. Reload to try again."}</p>
                  </>
                )}
              </section>

              <div className="sec-t" style={{ marginTop: "28px" }}>
                {"Contribution activity"}
              </div>
              <section className="box" data-od-id="activity">
                {activity?.items.length ? (
                  <ActivityFeed items={activity.items} now={now} />
                ) : (
                  <p className="na">
                    {activity
                      ? isMe
                        ? "Nothing yet. Commits you push to a repository's default branch, change requests and reviews show here. Commits count when their author email is one of your verified emails."
                        : `${username} has no public activity yet.`
                      : "Activity could not be loaded just now. Reload to try again."}
                  </p>
                )}
              </section>
            </section>

            <section id="p-repos" hidden>
              {repos.length ? (
                <div className="pins" data-all="">
                  {repos.map((r) => (
                    <RepoCard key={r.id} r={r} now={now} />
                  ))}
                </div>
              ) : (
                empty
              )}
              {repos.length > 0 && <p className="na" style={{ marginTop: "14px" }}>{`${plural(repos.length, "repository", "repositories")}, newest first.`}</p>}
            </section>
            <section id="p-stars" hidden>
              <div className="box">
                <p className="na">{"Not available yet. Starring arrives with the stars API."}</p>
              </div>
            </section>
          </div>
        </div>
      </main>
      <AppPageBehaviors page="profile" body={{ nav: "" }} />
    </>
  );
}
