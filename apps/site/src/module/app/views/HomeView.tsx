// /dashboard: what needs you, the latest runs, how each default branch stands, and the runners
// and tokens doing the work. Every number comes from the API; where it stopped reading, the
// number says "+". The design's "time saved" is not here: nothing measures it yet.
import Link from "next/link";
import { LiveRefresh } from "@/components/LiveRefresh";
import { actionsPath, crPath, newRepoPath, runPath } from "@/lib/paths";
import { clock, runTitle, RunsTable, type RunRow } from "@/module/actions/components/RunsTable";
import { finished, RUN_KINDS, type Run } from "@/module/actions/format";
import { weekStats } from "@/module/actions/stats";
import { AppPage, PageHead } from "../components/AppPage";
import { Ico } from "../components/Ico";
import type { Runner } from "../components/runners/RunnersPanel";
import { runKind, St, Strip } from "../components/State";
import { ago, agoPhrase, plural } from "../format";
import type { Token } from "../server/account";
import type { HomeData } from "../server/home";

export const homeMeta = { title: "Home · Lorx", description: "" };

const RECENT = 6;
/** Rows of "Needs you" before the rest are counted. */
const NEEDS = 6;
/** Repositories followed live: the API allows a client 100 topics. */
const LIVE_TOPICS = 100;
const DAY = 86400_000;

type Props = { username: string; data: HomeData; mine: boolean; gitOrigin: string; now: number };

/** Each repository's newest run on its default branch. */
function onMain(data: HomeData): { owner: string; name: string; run: Run }[] {
  return data.runs.flatMap((r) => {
    const run = r.runs.find((x) => x.branch === r.defaultBranch);
    return run ? [{ owner: r.owner, name: r.name, run }] : [];
  });
}

export function HomeView({ username, data, mine, gitOrigin, now }: Props) {
  const { repos, runs, runners, tokens } = data;
  const rows: RunRow[] = runs
    .flatMap((r) => r.runs.map((run) => ({ run, owner: r.owner, repo: r.name })))
    .filter((r) => !mine || r.run.actor === username)
    .sort((a, b) => Date.parse(b.run.created_at) - Date.parse(a.run.created_at));
  const machines = runners.ok ? runners.data : [];
  const online = machines.filter((r) => r.state !== "offline").length;
  const sub = [
    plural(repos.length, "repository", "repositories"),
    machines.length ? `${online} of ${plural(machines.length, "runner", "runners")} online` : runners.ok ? "no runners yet" : null,
  ].filter(Boolean);
  const live = (
    <LiveRefresh
      topics={runs.slice(0, LIVE_TOPICS).map((r) => `repo:${r.owner}/${r.name}`)}
      kinds={[...RUN_KINDS, "change_request_opened", "change_request_updated"]}
      active={rows.some((r) => !finished(r.run.status))}
      fallbackEvery={30_000}
      alsoPoll={runs.length > LIVE_TOPICS}
    />
  );

  if (!repos.length)
    return (
      <AppPage page="dashboard">
        <PageHead title="Home" sub={`Welcome to Lorx, ${username}.`} />
        <Start username={username} gitOrigin={gitOrigin} />
      </AppPage>
    );

  const stats = weekStats(
    runs.map((r) => (mine ? r.runs.filter((x) => x.actor === username) : r.runs)),
    now,
  );
  const main = onMain(data);

  return (
    <AppPage page="dashboard">
      <PageHead
        title="Home"
        sub={sub.join(" · ")}
        acts={
          <nav className="seg" aria-label="Whose runs">
            <Link className={mine ? undefined : "on"} href="/dashboard" aria-current={mine ? undefined : "true"}>
              Everything
            </Link>
            <Link className={mine ? "on" : undefined} href="/dashboard?mine=1" aria-current={mine ? "true" : undefined}>
              Mine
            </Link>
          </nav>
        }
      />
      <div className="sumrow pulse n4" data-od-id="pulse">
        <div>
          <p className="k">Runs this week</p>
          <p className="v">
            {stats.runs}
            {stats.atLeast ? "+" : ""} {stats.change != null ? <small>{`${stats.change > 0 ? "+" : ""}${stats.change}%`}</small> : null}
          </p>
        </div>
        <div>
          <p className="k">Steps from cache</p>
          <p className="v">{stats.cached != null ? `${stats.cached}%` : "—"}</p>
        </div>
        <div>
          <p className="k">Median run</p>
          <p className="v">{stats.median != null ? (stats.median < 1 ? "<1s" : stats.median < 60 ? `${Math.round(stats.median)}s` : clock(stats.median)) : "—"}</p>
        </div>
        <div>
          <p className="k">Jobs left out</p>
          <p className="v">
            {stats.leftOut}
            {stats.atLeast ? "+" : ""} <small>paths or branch didn&apos;t match</small>
          </p>
        </div>
      </div>
      <div className="home">
        <div className="stack">
          <Needs username={username} data={data} main={main} now={now} />
          <section className="panel" data-od-id="recent-runs">
            <div className="panel-h">
              <h2>Recent runs</h2>
              <div className="r">
                <Link href="/actions">
                  All runs <Ico n="chevR" />
                </Link>
              </div>
            </div>
            {rows.length ? (
              <RunsTable rows={rows.slice(0, RECENT)} now={now} showRepo={repos.length > 1} />
            ) : (
              <div className="none">
                <b>{mine ? "None of your own yet" : "No runs yet"}</b>
                {mine ? (
                  "Runs started by your pushes show here."
                ) : (
                  <>
                    Add <code>.lorx/actions/ci.yml</code> to a repository and push, or try it first with <code>bit run</code>.
                  </>
                )}
              </div>
            )}
          </section>
        </div>
        <div className="stack">
          {main.length ? (
            <section className="panel" data-od-id="on-main">
              <div className="panel-h">
                <h2>On {new Set(runs.map((r) => r.defaultBranch)).size === 1 ? runs[0].defaultBranch : "default branches"}</h2>
              </div>
              {main.slice(0, 8).map(({ owner, name, run }) => (
                <Link className="mainrow" href={runPath(owner, name, run.number)} key={`${owner}/${name}`}>
                  <St kind={runKind(run)} label={run.status} />
                  <span className="ell">{name}</span>
                  <Strip run={run} />
                  <span className="m">{ago(run.created_at, now)}</span>
                </Link>
              ))}
            </section>
          ) : null}
          <Machines runners={runners} now={now} />
          <Agents tokens={tokens} now={now} />
        </div>
      </div>
      {live}
    </AppPage>
  );
}

function Needs({ username, data, main, now }: { username: string; data: HomeData; main: ReturnType<typeof onMain>; now: number }) {
  const items: { key: string; at: number; node: React.ReactNode }[] = [];
  // Open change requests someone else wrote: you are who can review and merge them.
  for (const { cr, owner, repo } of data.crs.items) {
    if (cr.state !== "open" || !cr.author || cr.author === username) continue;
    items.push({
      key: `cr-${owner}/${repo}#${cr.number}`,
      at: Date.parse(cr.updated_at),
      node: (
        <>
          <Ico n="cr" />
          <div>
            <p className="ti">{cr.title}</p>
            <p className="me">
              {repo} · CR #{cr.number} · opened by {cr.author}
            </p>
          </div>
          <Link className="btn sm" href={crPath(owner, repo, cr.number)}>
            Review
          </Link>
        </>
      ),
    });
  }
  for (const { owner, name, run } of main) {
    if (!["failed", "error"].includes(run.status)) continue;
    const failed = run.jobs_summary.filter((j) => j.status === "failed").map((j) => j.key);
    items.push({
      key: `run-${owner}/${name}#${run.number}`,
      at: Date.parse(run.created_at),
      node: (
        <>
          <St kind="failed" label="failed" />
          <div>
            <p className="ti">
              {run.workflow} #{run.number} failed on {run.branch}
            </p>
            <p className="me">{[name, ...failed.slice(0, 2), runTitle(run)].join(" · ")}</p>
          </div>
          <Link className="btn ghost sm" href={runPath(owner, name, run.number)}>
            Open
          </Link>
        </>
      ),
    });
  }
  for (const r of data.runners.ok ? data.runners.data : []) {
    // One that has been away a week was put away, not lost.
    if (r.state !== "offline" || !r.last_seen_at || now - Date.parse(r.last_seen_at) > 7 * DAY) continue;
    items.push({
      key: `runner-${r.id}`,
      at: Date.parse(r.last_seen_at),
      node: (
        <>
          <Ico n="runner" />
          <div>
            <p className="ti">{r.name} went offline</p>
            <p className="me">
              last seen {agoPhrase(r.last_seen_at, now)} · labels {r.labels.join(", ")}
            </p>
          </div>
          <Link className="btn ghost sm" href="/settings/runners">
            Runners
          </Link>
        </>
      ),
    });
  }
  items.sort((a, b) => b.at - a.at);
  const unread = [...new Set([...data.crs.failed, ...data.runs.filter((r) => r.failed).map((r) => `${r.owner}/${r.name}`)])];
  return (
    <section className="panel raised" data-od-id="needs-you">
      <div className="panel-h">
        <h2>Needs you</h2>
        {items.length ? (
          <span className="pill" style={{ marginLeft: 2 }}>
            {items.length}
          </span>
        ) : null}
      </div>
      {items.slice(0, NEEDS).map((i) => (
        <div className="need" key={i.key}>
          {i.node}
        </div>
      ))}
      {items.length > NEEDS ? (
        <p className="need-more">
          and {items.length - NEEDS} more in <Link href="/change-requests">change requests</Link> and <Link href="/actions?status=failed">failed runs</Link>
        </p>
      ) : null}
      {items.length ? null : (
        <div className="none">
          <b>Nothing is waiting on you</b>
          Change requests from others, failures on a default branch and runners that drop off show here.
        </div>
      )}
      {unread.length ? <p className="need-more">Couldn&apos;t read {unread.length > 5 ? `${unread.length} of your repositories` : unread.join(", ")}, so something there may be missing here.</p> : null}
    </section>
  );
}

function Machines({ runners, now }: { runners: HomeData["runners"]; now: number }) {
  const list: Runner[] = runners.ok ? runners.data : [];
  return (
    <section className="panel" data-od-id="home-runners">
      <div className="panel-h">
        <h2>Runners</h2>
        <div className="r">
          <Link href="/settings/runners">
            Add <Ico n="plus" />
          </Link>
        </div>
      </div>
      {list.slice(0, 6).map((r) => (
        <div className="rn" key={r.id}>
          <span className={r.state === "offline" ? "dot off" : r.job_id ? "dot busy" : "dot"} />
          <span className="ell">{r.name}</span>
          <span className="lab">{[r.os, r.arch].filter(Boolean).join(" · ")}</span>
          <span className="on" title={r.last_seen_at ? `Last seen ${agoPhrase(r.last_seen_at, now)}` : undefined}>
            {r.state === "offline" ? "offline" : r.job_id ? "running a job" : r.state}
          </span>
        </div>
      ))}
      {list.length ? null : <p className="rn faint">{runners.ok ? "None yet. Any machine with bit can take jobs." : runners.message}</p>}
    </section>
  );
}

/** The access tokens in use, newest use first: what agents and scripts act through. */
function Agents({ tokens, now }: { tokens: HomeData["tokens"]; now: number }) {
  const live: Token[] = tokens.ok ? tokens.data.filter((t) => t.status === "active").sort((a, b) => (b.last_used_at ?? "").localeCompare(a.last_used_at ?? "")) : [];
  return (
    <section className="panel" data-od-id="home-agents">
      <div className="panel-h">
        <Ico n="bot" />
        <h2>Agents</h2>
        <div className="r mono" style={{ fontSize: 11.5 }}>
          <Link href="/settings/integrations">via MCP</Link>
        </div>
      </div>
      {live.slice(0, 4).map((t) => (
        <div className="rn" key={t.id}>
          <span className="ell">{t.name}</span>
          <span className="lab">{`runs: ${t.permissions.runs}`}</span>
          <span className="on">{t.last_used_at ? `used ${agoPhrase(t.last_used_at, now)}` : "never used"}</span>
        </div>
      ))}
      {live.length ? null : (
        <p className="rn faint">
          {tokens.ok ? (
            <span>
              No tokens yet. <Link href="/settings/integrations">Connect an agent</Link>
            </span>
          ) : (
            tokens.message
          )}
        </p>
      )}
    </section>
  );
}

function Cmd({ text }: { text: string }) {
  return (
    <div className="code">
      <span className="p">$</span>
      <span className="ell">{text}</span>
      <button type="button" className="cp" data-copy={text} data-copy-msg="Command copied.">
        Copy
      </button>
    </div>
  );
}

/** A new account: three things that make the rest of this page fill in. */
function Start({ username, gitOrigin }: { username: string; gitOrigin: string }) {
  return (
    <section className="panel raised start" data-od-id="start">
      <ol className="nsteps">
        <li className="cur">
          <p className="nt">Create a repository</p>
          <p>Every repository is an ordinary git repository. Push an existing one, or start empty.</p>
          <Link className="btn pri sm" href={newRepoPath()}>
            <Ico n="plus" />
            New repository
          </Link>
        </li>
        <li>
          <p className="nt">Push to it</p>
          <Cmd text={`git remote add lorx ${gitOrigin}/${username}/my-project.git && git push lorx main`} />
        </li>
        <li>
          <p className="nt">Run its CI</p>
          <p>
            Add <code>.lorx/actions/ci.yml</code>, then try it on your machine with the same engine.
          </p>
          <Cmd text="bit run" />
        </li>
      </ol>
    </section>
  );
}
