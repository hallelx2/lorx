// The conversation: the request's timeline (every kind TimelineEntry documents), its threads
// and its reviews, merged in time order, in the design's .thread / .tl-item markup.
import Link from "next/link";
import { Icon, type IconId } from "@/module/app/components/Icon";
import { commitPath, crPath } from "@/lib/paths";
import { ago, exact, METHOD_LABEL, sha7, short } from "../format";
import type { MergeMethod, Review, Thread, TimelineEntry } from "../types";
import { ThreadCard } from "../client/ThreadCard";
import { Initial } from "./Avatar";
import { Markdown } from "./Markdown";

type Ctx = { owner: string; repo: string; n: number; baseRef: string };

type Item = { at: string; key: string; node: React.ReactNode };

const str = (v: unknown) => (typeof v === "string" ? v : v == null ? "" : String(v));

function Ev({ icon, cls = "", actor, children, at }: { icon: IconId; cls?: string; actor?: string | null; children: React.ReactNode; at: string }) {
  return (
    <div className="tl-item">
      <div className="tl-av">
        <span className={`sys ${cls}`}>
          <Icon id={icon} />
        </span>
      </div>
      <div className="tl-ev">
        {actor ? <b>{actor}</b> : <b>Lorx</b>} {children}
        <time dateTime={at} title={exact(at)}>
          {short(at)}
        </time>
      </div>
    </div>
  );
}

const C = ({ children }: { children: React.ReactNode }) => <code style={{ fontSize: "12.5px" }}>{children}</code>;

function entry(e: TimelineEntry, c: Ctx, i: number): Item | null {
  const d = (e.data ?? {}) as Record<string, unknown>;
  const k = `e${i}`;
  const at = e.at;
  const who = e.actor;
  switch (e.kind) {
    case "opened":
      return null; // the description card says who opened it and when
    // The conversation's own entries (not in TimelineEntry's documented kinds, but the server
    // writes them): comments, replies and reviews are drawn as their cards, and an edited or
    // deleted comment shows as such in its card, so only resolving is an event of its own.
    case "commented":
    case "replied":
    case "reviewed":
    case "comment_edited":
    case "comment_deleted":
      return null;
    case "resolved":
    case "unresolved":
      return {
        at,
        key: k,
        node: (
          <Ev icon={e.kind === "resolved" ? "d-okc" : "i-chat"} cls={e.kind === "resolved" ? "ok" : ""} actor={who} at={at}>
            {e.kind === "resolved" ? "resolved" : "reopened"} <a href={`#t-${str(d.thread)}`}>a thread</a>
          </Ev>
        ),
      };
    case "revision": {
      const rev = Number(d.revision);
      return {
        at,
        key: k,
        node: (
          <Ev icon="i-commit" actor={who} at={at}>
            {d.forced ? "force-pushed" : "pushed"} revision {rev}: <C>{sha7(str(d.before))}</C> → <C>{sha7(str(d.head))}</C>{" "}
            {rev > 1 ? (
              <Link href={`${crPath(c.owner, c.repo, c.n)}?since=${rev - 1}#files`} style={{ fontWeight: 500, marginLeft: "6px" }}>
                What changed
              </Link>
            ) : null}
          </Ev>
        ),
      };
    }
    case "retitled":
      return {
        at,
        key: k,
        node: (
          <Ev icon="d-edit" actor={who} at={at}>
            changed the title from <del>{str(d.from)}</del> to <b>{str(d.to)}</b>
          </Ev>
        ),
      };
    case "edited":
      return { at, key: k, node: <Ev icon="d-edit" actor={who} at={at}>edited the description</Ev> };
    case "ready":
      return { at, key: k, node: <Ev icon="i-eye" actor={who} at={at}>marked this ready for review</Ev> };
    case "draft":
      return { at, key: k, node: <Ev icon="d-edit" actor={who} at={at}>converted this to a draft</Ev> };
    case "base_changed":
      return {
        at,
        key: k,
        node: (
          <Ev icon="i-branch" actor={who} at={at}>
            changed the base from <C>{str(d.from)}</C> to <C>{str(d.to)}</C>
          </Ev>
        ),
      };
    case "closed":
      return {
        at,
        key: k,
        node: (
          <Ev icon="d-x" cls="bad" actor={who} at={at}>
            closed this{d.draft ? " (a draft)" : ""}
            {d.reason ? <>: “{str(d.reason)}”</> : null}
          </Ev>
        ),
      };
    case "reopened":
      return { at, key: k, node: <Ev icon="i-cr" cls="ok" actor={who} at={at}>reopened this</Ev> };
    case "merged":
      return {
        at,
        key: k,
        node: (
          <Ev icon="i-merge" cls="fill" actor={who} at={at}>
            merged this into <C>{c.baseRef}</C>
            {d.sha ? (
              <>
                {" "}
                at{" "}
                <Link href={commitPath(c.owner, c.repo, str(d.sha))}>
                  <C>{sha7(str(d.sha))}</C>
                </Link>
              </>
            ) : null}
          </Ev>
        ),
      };
    case "head_deleted":
      return { at, key: k, node: <Ev icon="d-trash" actor={who} at={at}>deleted the head branch</Ev> };
    case "head_restored":
      return { at, key: k, node: <Ev icon="i-branch" actor={who} at={at}>restored the head branch</Ev> };
    case "revert_opened":
      return {
        at,
        key: k,
        node: (
          <Ev icon="d-history" actor={who} at={at}>
            opened <Link href={crPath(c.owner, c.repo, str(d.number))}>#{str(d.number)}</Link> to revert this, from <C>{str(d.branch)}</C>
          </Ev>
        ),
      };
    case "auto_merge_enabled": {
      const m = str(d.method) as MergeMethod;
      return {
        at,
        key: k,
        node: (
          <Ev icon="d-clock" cls="ok" actor={who} at={at}>
            turned on auto-merge ({(METHOD_LABEL[m] ?? m).toLowerCase()}
            {d.delete_branch ? ", then delete the branch" : ""})
          </Ev>
        ),
      };
    }
    case "auto_merge_disabled":
      return {
        at,
        key: k,
        node: (
          <Ev icon="d-clock" actor={who} at={at}>
            {who ? "turned off auto-merge" : "auto-merge turned itself off"}
            {d.reason ? <>: {str(d.reason)}</> : null}
          </Ev>
        ),
      };
    default:
      return {
        at,
        key: k,
        node: (
          <Ev icon="d-dots" actor={who} at={at}>
            {e.kind.replace(/_/g, " ")}
          </Ev>
        ),
      };
  }
}

const VERDICT: Record<string, [string, IconId, string]> = {
  approve: ["approved these changes", "d-okc", "ok"],
  request_changes: ["requested changes", "d-fail", "bad"],
  comment: ["reviewed", "i-review", ""],
};

function reviewItem(r: Review): Item {
  const [words, icon, cls] = VERDICT[r.verdict] ?? [`reviewed (${r.verdict})`, "i-review", ""];
  const tail = (
    <>
      {" "}
      revision {r.revision}
      {r.stale ? <span className="lb" style={{ marginLeft: "6px" }}>Outdated</span> : null}
      {r.threads.length ? ` · ${r.threads.length} inline comment${r.threads.length === 1 ? "" : "s"}` : ""}
    </>
  );
  if (!r.body.trim()) {
    return {
      at: r.created_at,
      key: `r${r.id}`,
      node: (
        <Ev icon={icon} cls={cls} actor={r.author} at={r.created_at}>
          {words}
          {tail}
        </Ev>
      ),
    };
  }
  return {
    at: r.created_at,
    key: `r${r.id}`,
    node: (
      <div className="tl-item" id={`review-${r.id}`}>
        <div className="tl-av">
          <Initial name={r.author} size={24} />
        </div>
        <div className="cmt">
          <div className="cmt-h">
            <Icon id={icon} className={cls === "ok" ? "ok" : cls === "bad" ? "bad" : undefined} />
            <b>{r.author ?? "someone"}</b>
            <span className="when" title={exact(r.created_at)}>
              {words} {ago(r.created_at)}
            </span>
            <span className="when">{tail}</span>
          </div>
          <div className="cmt-b">
            <Markdown text={r.body} empty="" />
          </div>
        </div>
      </div>
    ),
  };
}

function threadItem(t: Thread): Item {
  const first = t.comments[0];
  return {
    at: first?.created_at ?? "",
    key: `t${t.id}`,
    node: (
      <div className="tl-item">
        <div className="tl-av">
          <Initial name={first?.author} size={24} />
        </div>
        <ThreadCard thread={t} />
      </div>
    ),
  };
}

export function Timeline({ ctx, timeline, threads, reviews, first }: { ctx: Ctx; timeline: TimelineEntry[]; threads: Thread[]; reviews: Review[]; first: React.ReactNode }) {
  const items: Item[] = [
    ...timeline.map((e, i) => entry(e, ctx, i)).filter((x): x is Item => !!x),
    ...reviews.map(reviewItem),
    ...threads.map(threadItem),
  ];
  // Stable: entries at the same instant keep the order the server gave them.
  const sorted = items.map((x, i) => [x, i] as const).sort((a, b) => a[0].at.localeCompare(b[0].at) || a[1] - b[1]);
  return (
    <div className="thread" data-thread="">
      {first}
      {sorted.map(([x]) => (
        <div key={x.key} style={{ display: "contents" }}>
          {x.node}
        </div>
      ))}
    </div>
  );
}
