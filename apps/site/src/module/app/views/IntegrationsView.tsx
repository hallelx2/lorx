// /settings/integrations: the GitHub repositories whose CI runs here, and how agents connect
// over MCP. Agent sessions have no API yet.
import Link from "next/link";
import { connectGithubPath, repoGithubPath, repoPath, runPath } from "@/lib/paths";
import { AppPage, PageHead } from "../components/AppPage";
import { GithubFlowArt } from "../components/Art";
import { Ico } from "../components/Ico";
import { McpSetup } from "../components/McpSetup";
import { ago, agoPhrase, plural } from "../format";
import type { IntegrationsData } from "../server/integrations";

export const integrationsMeta = { title: "Integrations · Lorx", description: "" };

/** The tools crates/lorx-server/src/mcp serves; scripts/app-static.test.ts holds the two together. */
export const MCP_TOOLS = [
  "list_repositories",
  "get_repository",
  "list_runs",
  "get_run",
  "get_run_logs",
  "trigger_run",
  "cancel_run",
  "rerun_run",
  "list_runners",
  "create_runner_token",
  "list_pull_requests",
  "get_pull_request",
] as const;

const PILL: Record<string, [string, string]> = {
  passed: ["pill cached", "✓"],
  failed: ["pill fail", "✕"],
  error: ["pill fail", "✕"],
  running: ["pill run", "running"],
  queued: ["pill run", "queued"],
  cancelled: ["pill out", "cancelled"],
};

export function IntegrationsView({ data, mcpUrl, now }: { data: IntegrationsData; mcpUrl: string; now: number }) {
  const { linked, unread, repos, tokens } = data;
  const taken = new Set(linked.map((l) => `${l.owner}/${l.name}`));
  const free = repos.filter((r) => !taken.has(`${r.owner}/${r.name}`));
  const live = tokens.ok ? tokens.data.filter((t) => t.status === "active") : [];
  return (
    <AppPage page="integrations">
      <PageHead title="Integrations" sub="Run GitHub repositories' CI on Lorx. Give agents the same access you have." />
      <div className="panel raised ihero grid-bg">
        <GithubFlowArt />
      </div>
      <div className="cols two">
        <section className="panel" data-od-id="github">
          <div className="panel-h">
            <Ico n="github" />
            <h2>GitHub</h2>
            {linked.length ? <div className="r">{linked.length} linked</div> : null}
          </div>
          {linked.length ? (
            <div className="ledger-w">
              <table className="ledger">
                <thead>
                  <tr>
                    <th>GitHub repository</th>
                    <th className="hide-m">Runs on</th>
                    <th>Check</th>
                    <th style={{ textAlign: "right" }}>Last run</th>
                  </tr>
                </thead>
                <tbody>
                  {linked.map(({ owner, name, link, run: last }) => {
                    const run = last === "unread" ? null : last;
                    const [cls, word] = run ? (PILL[run.status] ?? ["pill", run.status]) : ["pill", last ? "couldn't read its runs" : "no run yet"];
                    return (
                      <tr key={link.full_name}>
                        <td className="t">
                          <Link href={repoGithubPath(owner, name)}>{link.full_name}</Link>
                        </td>
                        <td className="m hide-m">
                          <Link href={repoPath(owner, name)}>{name}</Link>
                        </td>
                        <td>
                          {link.access_lost_at ? (
                            <Link className="pill fail" href={connectGithubPath()}>
                              no access
                            </Link>
                          ) : !link.enabled ? (
                            <span className="pill out">paused</span>
                          ) : run ? (
                            <Link className={cls} href={runPath(owner, name, run.number)}>
                              Lorx / {run.workflow} {word}
                            </Link>
                          ) : (
                            <span className={cls}>{word}</span>
                          )}
                        </td>
                        <td className="num faint">{run ? ago(run.created_at, now) : "—"}</td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          ) : (
            <div className="none">
              <b>No GitHub repository linked</b>
              Connect one and its pushes and pull requests run here, reporting back as checks.
            </div>
          )}
          {unread.length ? <p className="need-more">Couldn&apos;t read the links of {unread.join(", ")} just now.</p> : null}
          <div className="panel-f">
            <Link className="btn pri sm" href={connectGithubPath()}>
              <Ico n="github" />
              Connect GitHub
            </Link>
            {free.length ? (
              <div className="dd">
                <button type="button" className="btn sm" data-dd="m-link" aria-expanded="false">
                  <Ico n="link" />
                  Link by hand
                </button>
                <div className="menu left" id="m-link" hidden>
                  <div className="menu-h">Which Lorx repository should run it?</div>
                  {free.slice(0, 12).map((r) => (
                    <Link key={r.name} href={repoGithubPath(r.owner, r.name)}>
                      {r.name}
                    </Link>
                  ))}
                </div>
              </div>
            ) : null}
            <button type="button" className="btn ghost sm" data-copy="bit import github owner/name" data-copy-msg="Command copied.">
              bit import github
            </button>
          </div>
        </section>
        <section className="panel" data-od-id="mcp">
          <div className="panel-h">
            <Ico n="bot" />
            <h2>Agents · MCP</h2>
            {tokens.ok ? <div className="r">{plural(live.length, "token", "tokens")}</div> : null}
          </div>
          <div style={{ padding: 18 }}>
            <div className="code" style={{ marginBottom: 14 }}>
              <span className="p">↗</span>
              <span className="v">{mcpUrl}</span>
              <button type="button" className="cp" data-copy={mcpUrl} data-copy-msg="Address copied.">
                Copy
              </button>
            </div>
            <McpSetup url={mcpUrl} tools={MCP_TOOLS} />
          </div>
          {live.slice(0, 5).map((t) => (
            <div className="mainrow" key={t.id}>
              <Ico n="key" />
              <span className="nm">{t.name}</span>
              <span className="m">
                runs: {t.permissions.runs} · {t.last_used_at ? `used ${agoPhrase(t.last_used_at, now)}` : "never used"}
              </span>
            </div>
          ))}
          <div className="mainrow">
            <span className="nm faint">{tokens.ok ? "An agent signs in with an access token" : tokens.message}</span>
            <Link className="m" href="/settings/account#tokens">
              Manage tokens
            </Link>
          </div>
        </section>
      </div>
    </AppPage>
  );
}
