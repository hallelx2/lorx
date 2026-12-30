// What an account has been doing (HAL-1597): commits to default branches grouped by repository
// and day, change requests opened and merged, and reviews, newest first. From GET
// /users/{username}/activity, rendered on the server.
import { Icon, type IconId } from "@/module/app/components/Icon";
import Link from "next/link";
import { commitPath, crPath, repoPath } from "@/lib/paths";
import { agoPhrase, exact } from "../format";
import type { ActivityItem } from "../server/activity";

export const activityCss = String.raw`
  .acts-feed { display: grid; }
  .act { display: grid; grid-template-columns: 32px minmax(0, 1fr); gap: 12px; padding: 14px 20px; border-top: 1px solid var(--line); }
  .acts-feed .act:first-child { border-top: 0; }
  .act-ic { width: 32px; height: 32px; border-radius: 50%; display: grid; place-items: center; background: var(--tint); box-shadow: inset 0 0 0 1px var(--line); color: var(--ink-2); }
  .act-ic svg { width: 16px; height: 16px; }
  .act-l { font-size: 14px; line-height: 1.5; color: var(--fg); overflow-wrap: anywhere; }
  .act-l a { font-weight: 600; }
  .act-l a:hover, .act-c a:hover { text-decoration: underline; text-underline-offset: 3px; }
  .act-l time { color: var(--muted); font-size: 12.5px; margin-left: 8px; white-space: nowrap; }
  .act-c { display: grid; gap: 4px; margin-top: 8px; font-size: 13px; color: var(--ink-2); }
  .act-c div { display: flex; gap: 8px; min-width: 0; }
  .act-c code { font: 500 12px var(--mono); color: var(--muted); flex: none; }
  .act-c span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .act-more { font-size: 12.5px; color: var(--muted); }
  .act-state { font-size: 12px; color: var(--muted); padding: 1px 8px; border-radius: 999px; box-shadow: inset 0 0 0 1px var(--line); margin-left: 6px; white-space: nowrap; }
`;

function split(full: string): [string, string] {
  const i = full.indexOf("/");
  return [full.slice(0, i), full.slice(i + 1)];
}

function RepoLink({ full }: { full: string }) {
  const [o, n] = split(full);
  return <Link href={repoPath(o, n)}>{full}</Link>;
}

const VERDICT: Record<string, string> = {
  approve: "approved",
  request_changes: "requested changes on",
  comment: "reviewed",
};

function Row({ icon, children }: { icon: IconId; children: React.ReactNode }) {
  return (
    <article className="act" data-activity="">
      <span className="act-ic" aria-hidden="true">
        <Icon id={icon} />
      </span>
      <div style={{ minWidth: 0 }}>{children}</div>
    </article>
  );
}

function When({ at, now }: { at: string; now: number }) {
  return (
    <time dateTime={at} title={exact(at)}>
      {agoPhrase(at, now)}
    </time>
  );
}

function Item({ item, now }: { item: ActivityItem; now: number }) {
  switch (item.kind) {
    case "commits": {
      const [o, n] = split(item.repo);
      return (
        <Row icon="i-commit">
          <p className="act-l">
            {`Committed ${item.count} time${item.count === 1 ? "" : "s"} to `}
            <RepoLink full={item.repo} />
            <When at={item.at} now={now} />
          </p>
          <div className="act-c">
            {item.commits.map((c) => (
              <div key={c.sha}>
                <code>
                  <Link href={commitPath(o, n, c.sha)}>{c.sha.slice(0, 7)}</Link>
                </code>
                <span title={c.summary}>{c.summary}</span>
              </div>
            ))}
            {item.count > item.commits.length ? <span className="act-more">{`and ${item.count - item.commits.length} more that day`}</span> : null}
          </div>
        </Row>
      );
    }
    case "change_request_opened": {
      const [o, n] = split(item.repo);
      return (
        <Row icon="i-cr">
          <p className="act-l">
            {"Opened "}
            <Link href={crPath(o, n, item.number)}>{`#${item.number} ${item.title}`}</Link>
            {" in "}
            <RepoLink full={item.repo} />
            <span className="act-state">{item.state}</span>
            <When at={item.at} now={now} />
          </p>
        </Row>
      );
    }
    case "change_request_merged": {
      const [o, n] = split(item.repo);
      return (
        <Row icon="i-merge">
          <p className="act-l">
            {"Merged "}
            <Link href={crPath(o, n, item.number)}>{`#${item.number} ${item.title}`}</Link>
            {" in "}
            <RepoLink full={item.repo} />
            <When at={item.at} now={now} />
          </p>
        </Row>
      );
    }
    case "review": {
      const [o, n] = split(item.repo);
      return (
        <Row icon="i-review">
          <p className="act-l">
            {`${VERDICT[item.verdict] ? VERDICT[item.verdict][0].toUpperCase() + VERDICT[item.verdict].slice(1) : "Reviewed"} `}
            <Link href={crPath(o, n, item.number)}>{`#${item.number} ${item.title}`}</Link>
            {" in "}
            <RepoLink full={item.repo} />
            <When at={item.at} now={now} />
          </p>
        </Row>
      );
    }
  }
}

export function ActivityFeed({ items, now }: { items: ActivityItem[]; now: number }) {
  return (
    <div className="acts-feed" data-activity-feed="">
      {items.map((i, n) => (
        <Item key={`${i.kind}-${i.at}-${n}`} item={i} now={now} />
      ))}
    </div>
  );
}
