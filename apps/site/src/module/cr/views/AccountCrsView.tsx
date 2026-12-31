// /change-requests: change requests across the account's repositories, most recently updated first.
import Link from "next/link";
import { LiveRefresh } from "@/components/LiveRefresh";
import { AppPage, PageHead } from "@/module/app/components/AppPage";
import type { AccountCrs } from "@/module/app/server/change-requests";
import type { RepoRuns } from "@/module/actions/data.server";
import { CrTable, runOf } from "../components/CrTable";
import { plural } from "../format";

export type AccountCrState = "open" | "merged" | "closed";
type Props = { data: AccountCrs; runs: RepoRuns[]; repos: number; state: AccountCrState; mine: boolean; me: string };

export function AccountCrsView({ data, runs, repos, state, mine, me }: Props) {
  const href = (s: AccountCrState, m: boolean) => {
    const p = new URLSearchParams();
    if (s !== "open") p.set("state", s);
    if (m) p.set("mine", "1");
    return `/change-requests${p.size ? `?${p}` : ""}`;
  };
  const items = data.items.filter((i) => !mine || i.cr.author === me);
  const runsOf = new Map(runs.map((r) => [`${r.owner}/${r.name}`, r.runs]));
  return (
    <AppPage page="change-requests">
      <PageHead title="Change requests" sub={`${data.open} open across ${plural(repos, "repository", "repositories")}`} />
      <section className="panel" data-od-id="cr-list">
        <div className="panel-h filt">
          <nav className="seg" aria-label="State">
            {(["open", "merged", "closed"] as const).map((s) => (
              <Link key={s} className={s === state ? "on" : undefined} href={href(s, mine)} aria-current={s === state ? "true" : undefined}>
                {s[0].toUpperCase() + s.slice(1)}
                {s === "open" && data.open ? <span className="mono"> {data.open}</span> : null}
              </Link>
            ))}
          </nav>
          <nav className="seg" aria-label="Author">
            <Link className={mine ? undefined : "on"} href={href(state, false)} aria-current={mine ? undefined : "true"}>
              Everyone
            </Link>
            <Link className={mine ? "on" : undefined} href={href(state, true)} aria-current={mine ? "true" : undefined}>
              Yours
            </Link>
          </nav>
        </div>
        {items.length ? (
          <CrTable rows={items.map((i) => ({ ...i, run: runOf(i.cr, runsOf.get(`${i.owner}/${i.repo}`) ?? []) }))} showRepo />
        ) : (
          <div className="none">
            <b>No {state} change requests</b>
            Open one from a branch with <code>bit cr create</code>.
          </div>
        )}
      </section>
      {data.failed.length ? <p className="faint-note">Couldn&apos;t read {data.failed.join(", ")} just now. Reload to try again.</p> : null}
      <LiveRefresh topics={runs.slice(0, 100).map((r) => `repo:${r.owner}/${r.name}`)} kinds={["change_request_opened", "change_request_updated"]} />
    </AppPage>
  );
}
