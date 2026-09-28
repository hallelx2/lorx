// /actions: the latest run of each of your repositories, newest activity first. The API has runs
// per repository only, so this reads each repository's latest run (a few at a time) and links to
// its Actions page.
import Link from "next/link";
import repoCss from "@/module/app/styles/repo";
import { AppPageBehaviors } from "@/module/app/behaviors/AppPageBehaviors";
import { actionsPath, newRepoPath, runPath } from "@/lib/paths";
import { ago, duration, elapsed, finished, iconClass, iconOf, lookOf, shortSha, statusWord, triggerWord, type Run } from "../format";
import css from "../styles";
import { PollWhileActive } from "../client/Live";

export type RepoLatest = { owner: string; name: string; visibility: string; latest: Run | null; failed: boolean };

export function ActionsHomeView({ repos, now }: { repos: RepoLatest[]; now: number }) {
  const withRuns = repos.filter((r) => r.latest);
  const without = repos.filter((r) => !r.latest);
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: repoCss + css }} />
      <main id="main" className="wrap page">
        <div className="ph">
          <div>
            <h1>Actions</h1>
            <p>The latest run in each of your repositories. Open one to see all its runs, jobs and logs.</p>
          </div>
        </div>
        {withRuns.length ? (
          <section className="box rows repo-runs" data-od-id="run-list">
            {withRuns.map(({ owner, name, latest }) => {
              const run = latest as Run;
              const look = lookOf(run.status);
              return (
                <div className="rrow" key={`${owner}/${name}`}>
                  <svg className={iconClass(look)} aria-label={statusWord(run.status)}>
                    <use href={`#${iconOf(look)}`} />
                  </svg>
                  <div className="t">
                    <Link href={actionsPath(owner, name)}>
                      {owner}/{name}
                    </Link>
                    <div className="sub">
                      <Link href={runPath(owner, name, run.number)}>
                        <b>
                          {run.workflow} #{run.number}
                        </b>
                      </Link>
                      <span>{statusWord(run.status)}</span>
                      <span>{triggerWord(run)}</span>
                      <code>{shortSha(run.commit)}</code>
                    </div>
                  </div>
                  <div className="br">{run.branch ? <code>{run.branch}</code> : null}</div>
                  <div className="when">
                    <b>{run.status === "queued" ? "queued" : duration(elapsed(run.started_at, run.finished_at, now))}</b>
                    {ago(run.created_at, now)}
                  </div>
                </div>
              );
            })}
          </section>
        ) : (
          <section className="box">
            <div className="empty" style={{ padding: "32px" }}>
              <b>No runs in your repositories yet</b>
              Add <code>.lorx/actions/ci.yml</code> to a repository and push: every push runs it.
              {repos.length ? null : (
                <>
                  {" "}
                  <Link href={newRepoPath()}>Create a repository</Link> first.
                </>
              )}
            </div>
          </section>
        )}
        {without.length ? (
          <p className="muted" style={{ fontSize: "13.5px", marginTop: "14px" }}>
            No runs yet in{" "}
            {without.map((r, i) => (
              <span key={`${r.owner}/${r.name}`}>
                {i ? ", " : ""}
                <Link href={actionsPath(r.owner, r.name)}>{r.name}</Link>
              </span>
            ))}
            .
          </p>
        ) : null}
      </main>
      <AppPageBehaviors page="code" body={{ nav: "actions", rtab: "" }} />
      <PollWhileActive active={withRuns.some((r) => !finished((r.latest as Run).status))} every={5000} />
    </>
  );
}
