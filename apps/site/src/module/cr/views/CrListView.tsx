// /{owner}/{repo}/crs: a repository's change requests, as the design's ChangeRequestsView draws
// them (its markup and CSS classes), filled from GET /repos/{o}/{r}/crs. Every filter is a URL
// (?state, ?author, ?q, ?sort, ?cursor), so the server renders each view and links can be shared.
import Link from "next/link";
import css from "@/module/app/styles/change-requests";
import { AppPageBehaviors } from "@/module/app/behaviors/AppPageBehaviors";
import { Icon } from "@/module/app/components/Icon";
import { crPath, crsPath } from "@/lib/paths";
import { ago, crNewPath, exact } from "../format";
import { SORTS, type CrList, type CrSummary, type ListState, type Repo, type Sort } from "../types";
import type { ListQuery } from "../data";
import { Initial } from "../components/Avatar";
import { LiveRepoHeader } from "../components/LiveRepoHeader";
import { LiveRefresh } from "@/components/LiveRefresh";
import crCss from "../styles";

type Props = { repo: Repo; list: CrList; query: ListQuery; me: string | null };

const TABS: [ListState, string, string][] = [
  ["open", "Open", "i-cr"],
  ["draft", "Drafts", "d-edit"],
  ["merged", "Merged", "i-merge"],
  ["closed", "Closed", "d-x"],
  ["all", "All", "d-list"],
];

function href(owner: string, name: string, q: Partial<ListQuery>): string {
  const p = new URLSearchParams();
  if (q.state && q.state !== "open") p.set("state", q.state);
  if (q.author) p.set("author", q.author);
  if (q.q) p.set("q", q.q);
  if (q.sort && q.sort !== "new") p.set("sort", q.sort);
  if (q.cursor) p.set("cursor", q.cursor);
  const s = p.toString();
  return `${crsPath(owner, name)}${s ? `?${s}` : ""}`;
}

function StateIcon({ s }: { s: string }) {
  if (s === "merged") return <Icon id="i-merge" />;
  if (s === "closed") return <Icon id="d-x" className="bad" />;
  if (s === "draft") return <Icon id="i-cr" />;
  return <Icon id="i-cr" className="open" />;
}

function Row({ owner, name, c }: { owner: string; name: string; c: CrSummary }) {
  const when = c.state === "merged" ? c.merged_at : c.state === "closed" ? c.closed_at : c.created_at;
  const verb = c.state === "merged" ? "merged" : c.state === "closed" ? "closed" : "opened";
  return (
    <div className="lrow">
      <StateIcon s={c.state} />
      <div className="t">
        <Link href={crPath(owner, name, c.number)}>{c.title}</Link>
        <span className="tags">
          {c.state === "draft" ? <span className="lb">Draft</span> : null}
          {c.head.deleted ? <span className="lb">Branch deleted</span> : null}
        </span>
        <div className="sub">
          <span>#{c.number}</span>
          <span title={when ? exact(when) : undefined}>
            {verb} {ago(when)}
            {c.author ? <> by {c.author}</> : null}
          </span>
          <code>
            {c.head.ref} → {c.base.ref}
          </code>
        </div>
      </div>
      <div className="side">
        <span className="hide-s" title={`Updated ${exact(c.updated_at)}`}>
          <Icon id="d-clock" /> {ago(c.updated_at)}
        </span>
        <Initial name={c.author} className="av-s" />
      </div>
    </div>
  );
}

export function CrListView({ repo, list, query, me }: Props) {
  const owner = repo.owner.username;
  const name = repo.name;
  const t = list.totals;
  const counts: Record<ListState, number | undefined> = {
    open: Number(t.open),
    draft: undefined,
    merged: Number(t.merged),
    closed: Number(t.closed),
    all: Number(t.open) + Number(t.merged) + Number(t.closed),
  };
  const authors = [...new Set([...(me ? [me] : []), ...list.items.map((c) => c.author).filter((a): a is string => !!a)])];
  const filtered = !!(query.author || query.q);
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css + crCss }} />
      <LiveRepoHeader repo={repo} rtab="crs" openCount={counts.open} />
      <main id="main" className="wrap page">
        <div className="toolbar" data-od-id="cr-toolbar">
          <form className="search" action={crsPath(owner, name)} role="search">
            <Icon id="i-search" />
            <input name="q" defaultValue={query.q ?? ""} placeholder="Filter by words in the title" aria-label="Filter change requests" />
            {query.state !== "open" ? <input type="hidden" name="state" value={query.state} /> : null}
            {query.author ? <input type="hidden" name="author" value={query.author} /> : null}
            {query.sort !== "new" ? <input type="hidden" name="sort" value={query.sort} /> : null}
          </form>
          <div className="dd">
            <button className="fbtn" data-dd="m-author" aria-expanded="false">
              <Icon id="i-users" />
              {"Author "}
              <b>{query.author === me ? "You" : (query.author ?? "")}</b>
              <Icon id="d-chev-d" />
            </button>
            <div className="menu" id="m-author" hidden>
              <Link className="mi" href={href(owner, name, { ...query, author: undefined, cursor: undefined })}>
                Anyone
              </Link>
              {authors.map((a) => (
                <Link key={a} className="mi" href={href(owner, name, { ...query, author: a, cursor: undefined })}>
                  {a === me ? "You" : a}
                </Link>
              ))}
              <form action={crsPath(owner, name)} style={{ padding: "6px 8px 4px" }}>
                <input className="inp" name="author" placeholder="Any username" aria-label="Author's username" style={{ height: "34px" }} />
                {query.state !== "open" ? <input type="hidden" name="state" value={query.state} /> : null}
                {query.q ? <input type="hidden" name="q" value={query.q} /> : null}
                {query.sort !== "new" ? <input type="hidden" name="sort" value={query.sort} /> : null}
              </form>
            </div>
          </div>
          <div className="dd">
            <button className="fbtn" data-dd="m-sort" aria-expanded="false">
              <Icon id="d-sort" />
              {SORTS[query.sort]}
              <Icon id="d-chev-d" />
            </button>
            <div className="menu" id="m-sort" hidden>
              {(Object.keys(SORTS) as Sort[]).map((s) => (
                <Link key={s} className="mi" href={href(owner, name, { ...query, sort: s, cursor: undefined })} aria-current={s === query.sort || undefined}>
                  {SORTS[s]}
                </Link>
              ))}
            </div>
          </div>
          <Link href={crNewPath(owner, name)} className="btn btn-dark btn-s">
            <Icon id="d-plus" />
            New change request
          </Link>
        </div>

        <section className="box" data-od-id="cr-list">
          <div className="box-h">
            <div className="utabs" role="tablist" data-state-tabs="">
              {TABS.map(([s, label, ic]) => (
                <Link key={s} role="tab" aria-selected={query.state === s} href={href(owner, name, { ...query, state: s, cursor: undefined })} className="cr-tab">
                  <Icon id={ic} />
                  {label} {counts[s] !== undefined ? <span className="n">{counts[s]}</span> : null}
                </Link>
              ))}
            </div>
            {filtered ? (
              <Link href={href(owner, name, { state: query.state, sort: query.sort })} className="r muted" style={{ fontSize: "13.5px", fontWeight: 500 }}>
                Clear filters
              </Link>
            ) : null}
          </div>
          <div className="rows" data-list="">
            {list.items.length ? (
              list.items.map((c) => <Row key={c.number} owner={owner} name={name} c={c} />)
            ) : (
              <div className="empty">
                <b>{filtered ? "No change requests match" : query.state === "open" ? "No open change requests" : `No ${query.state === "all" ? "" : query.state + " "}change requests`}</b>
                {filtered ? (
                  <>
                    Try a different filter, or{" "}
                    <Link href={href(owner, name, { state: query.state, sort: query.sort })} style={{ textDecoration: "underline" }}>
                      clear filters
                    </Link>
                    .
                  </>
                ) : (
                  <>
                    Push a branch, then{" "}
                    <Link href={crNewPath(owner, name)} style={{ textDecoration: "underline" }}>
                      open a change request
                    </Link>{" "}
                    from it.
                  </>
                )}
              </div>
            )}
          </div>
          {list.next_cursor || query.cursor ? (
            <div className="box-f cr-pager">
              {query.cursor ? (
                <Link className="btn btn-ghost btn-xs" href={href(owner, name, { ...query, cursor: undefined })}>
                  First page
                </Link>
              ) : null}
              {list.next_cursor ? (
                <Link className="btn btn-ghost btn-xs" href={href(owner, name, { ...query, cursor: list.next_cursor })} style={{ marginLeft: "auto" }}>
                  Next page
                  <Icon id="d-chev-r" />
                </Link>
              ) : null}
            </div>
          ) : null}
        </section>

        <div className="hint-bar">
          <Icon id="i-terminal" />
          {"From the terminal, "}
          <code>bit cr create</code>
          {" pushes your branch and opens the change."}
        </div>
      </main>
      <LiveRefresh topics={[`repo:${repo.full_name}`]} kinds={["change_request_opened", "change_request_updated"]} />
      <AppPageBehaviors page="cr-list" body={{ nav: "crs", rtab: "crs" }} />
    </>
  );
}
