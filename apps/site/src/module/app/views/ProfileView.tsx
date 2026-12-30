// /{owner}: an account and its repositories as the viewer may see them, a year of contributions
// and recent activity. Bio, links, followers and stars are not in the API, so they are not here.
import Link from "next/link";
import { profilePath } from "@/lib/paths";
import { ActivityFeed, activityCss } from "../components/ActivityFeed";
import { AppPage, PageHead } from "../components/AppPage";
import { ContributionCalendar, calendarCss } from "../components/ContributionCalendar";
import { FindRepo } from "../components/FindRepo";
import { RepoGrid } from "../components/RepoGrid";
import { plural } from "../format";
import type { Activity, Contributions } from "../server/activity";
import type { RepoCard } from "../server/repo-cards";

type Props = { username: string; name: string | null; isMe: boolean; cards: RepoCard[]; contributions: Contributions | null; activity: Activity | null; now: number };

export function ProfileView({ username, name, isMe, cards, contributions, activity, now }: Props) {
  return (
    <AppPage page="profile" css={calendarCss + activityCss}>
      <PageHead
        eyebrow={name && name !== username ? <Link href={profilePath(username)}>{username}</Link> : undefined}
        title={name || username}
        sub={`${plural(cards.length, isMe ? "repository" : "public repository", isMe ? "repositories" : "public repositories")}`}
        acts={
          <>
            {cards.length > 3 ? <FindRepo /> : null}
            {isMe ? (
              <Link className="btn ghost sm" href="/settings/account">
                Account settings
              </Link>
            ) : null}
          </>
        }
      />
      {cards.length || isMe ? <RepoGrid cards={cards} now={now} canCreate={isMe} /> : <p className="panel none">{username} has no public repositories.</p>}
      <p className="none" data-no-repos="" hidden>
        <b>No repository matches</b>
      </p>
      <div className="stack" style={{ marginTop: 18 }}>
        <section className="panel" data-od-id="contributions">
          <div className="panel-h">
            <h2>Contributions</h2>
          </div>
          {contributions ? <ContributionCalendar data={contributions} subject={isMe ? "you" : username} /> : <p className="none">Contributions could not be loaded just now. Reload to try again.</p>}
        </section>
        <section className="panel" data-od-id="activity">
          <div className="panel-h">
            <h2>Activity</h2>
          </div>
          {activity?.items.length ? (
            <ActivityFeed items={activity.items} now={now} />
          ) : (
            <p className="none">
              {!activity
                ? "Activity could not be loaded just now. Reload to try again."
                : isMe
                  ? "Nothing yet. Commits you push to a default branch, change requests and reviews show here. Commits count when their author email is one of your verified emails."
                  : `${username} has no public activity yet.`}
            </p>
          )}
        </section>
      </div>
    </AppPage>
  );
}
