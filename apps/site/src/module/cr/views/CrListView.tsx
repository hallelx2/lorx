// /{owner}/{repo}/crs: a repository's change requests. Every filter is a URL (?state, ?author,
// ?q, ?sort, ?cursor), so the server renders each view and links can be shared.
import Link from "next/link";
import { LiveRefresh } from "@/components/LiveRefresh";
import { crsPath } from "@/lib/paths";
import { RUN_KINDS, type Run } from "@/module/actions/format";
import { Ico } from "@/module/app/components/Ico";
import { CodePage } from "@/module/code/components/CodePage";
import { CrTable, runOf } from "../components/CrTable";
import type { ListQuery } from "../data";
import { crNewPath } from "../format";
import { SORTS, type CrList, type ListState, type Repo, type Sort } from "../types";

type Props = { repo: Repo; list: CrList; runs: Run[]; query: ListQuery; me: string | null };

const TABS: [ListState, string][] = [
  ["open", "Open"],
  ["draft", "Drafts"],
  ["merged", "Merged"],
  ["closed", "Closed"],
  ["all", "All"],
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

export function CrListView({ repo, list, runs, query, me }: Props) {
  const owner = repo.owner.username;
  const name = repo.name;
  const open = Number(list.totals.open);
  const to = (q: Partial<ListQuery>) => href(owner, name, { ...query, cursor: undefined, ...q });
  const filtered = !!(query.author || query.q);
  const hidden = (
    <>
      {query.state !== "open" ? <input type="hidden" name="state" value={query.state} /> : null}
      {query.author ? <input type="hidden" name="author" value={query.author} /> : null}
      {query.sort !== "new" ? <input type="hidden" name="sort" value={query.sort} /> : null}
    </>
  );
  return (
    <CodePage repo={repo} tab="crs" openCrs={open}>
      <section className="panel" data-od-id="cr-list">
        <div className="panel-h filt">
          <nav className="seg" aria-label="State" data-state-tabs="">
            {TABS.map(([s, label]) => (
              <Link key={s} className={query.state === s ? "on" : undefined} href={to({ state: s })} aria-current={query.state === s ? "true" : undefined}>
                {label}
                {s === "open" && open ? <span className="mono"> {open}</span> : null}
              </Link>
            ))}
          </nav>
          {me ? (
            <nav className="seg" aria-label="Author">
              <Link className={query.author ? undefined : "on"} href={to({ author: undefined })} aria-current={query.author ? undefined : "true"}>
                Everyone
              </Link>
              <Link className={query.author === me ? "on" : undefined} href={to({ author: me })} aria-current={query.author === me ? "true" : undefined}>
                Yours
              </Link>
            </nav>
          ) : null}
          {query.author && query.author !== me ? (
            <Link className="src" href={to({ author: undefined })}>
              by {query.author} <Ico n="x" />
            </Link>
          ) : null}
          <div className="r">
            <form action={crsPath(owner, name)} role="search">
              <label className="search rowf">
                <Ico n="search" />
                <input type="search" name="q" defaultValue={query.q ?? ""} placeholder="Find by title" aria-label="Find change requests by title" />
              </label>
              {hidden}
            </form>
            <div className="dd">
              <button type="button" className="src" data-dd="m-sort" aria-expanded="false">
                {SORTS[query.sort]}
                <Ico n="chevD" />
              </button>
              <div className="menu" id="m-sort" hidden>
                {(Object.keys(SORTS) as Sort[]).map((s) => (
                  <Link key={s} className="mi" href={to({ sort: s })} aria-current={s === query.sort ? "true" : undefined}>
                    {SORTS[s]}
                  </Link>
                ))}
              </div>
            </div>
            {me ? (
              <Link href={crNewPath(owner, name)} className="btn pri sm">
                <Ico n="plus" />
                New change request
              </Link>
            ) : null}
          </div>
        </div>
        {list.items.length ? (
          <CrTable rows={list.items.map((cr) => ({ cr, owner, repo: name, run: runOf(cr, runs) }))} />
        ) : (
          <div className="none">
            <b>{filtered ? "No change requests match" : query.state === "open" ? "No open change requests" : `No ${query.state === "all" ? "" : `${query.state} `}change requests`}</b>
            {filtered ? (
              <Link href={href(owner, name, { state: query.state, sort: query.sort })}>Clear filters</Link>
            ) : (
              <>
                Push a branch, then <Link href={crNewPath(owner, name)}>open a change request</Link> from it.
              </>
            )}
          </div>
        )}
      </section>
      {list.next_cursor || query.cursor ? (
        <nav className="pager" aria-label="Pages">
          {query.cursor ? (
            <Link className="btn ghost sm" href={to({})}>
              First page
            </Link>
          ) : null}
          {list.next_cursor ? (
            <Link className="btn ghost sm" href={to({ cursor: list.next_cursor })}>
              Next page
            </Link>
          ) : null}
        </nav>
      ) : null}
      <div className="dash-note" style={{ marginTop: 14 }}>
        <Ico n="bolt" />
        <div>
          Open one from your branch with <code>bit cr create</code>. Lorx runs CI and review before anyone looks.
        </div>
      </div>
      <LiveRefresh topics={[`repo:${repo.full_name}`]} kinds={["change_request_opened", "change_request_updated", ...RUN_KINDS]} />
    </CodePage>
  );
}
