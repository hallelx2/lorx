// Checks, commit statuses and deployments that Cloudflare, Vercel and other GitHub Apps
// reported, shown beside Lorx's own runs. Links are only http(s) URLs the API already kept.
import type { components } from "@lorx/api";

type Checks = components["schemas"]["CommitChecksOut"];
type Linear = components["schemas"]["LinearIssueOut"];

function word(status: string, conclusion?: string | null) {
  if (conclusion) return conclusion.replace(/_/g, " ");
  return status.replace(/_/g, " ");
}

function pill(status: string, conclusion?: string | null) {
  const v = conclusion ?? status;
  if (v === "success" || v === "passed") return "pill";
  if (v === "failure" || v === "error" || v === "failed" || v === "timed_out") return "pill fail";
  return "pill";
}

function LinkOut({ href, children }: { href?: string | null; children: React.ReactNode }) {
  if (!href) return <>{children}</>;
  return (
    <a className="lnk" href={href} target="_blank" rel="noopener noreferrer nofollow">
      {children}
    </a>
  );
}

export function ExternalChecks({ checks }: { checks?: Checks | null }) {
  const items = checks?.checks ?? [];
  const deployments = checks?.deployments ?? [];
  if (!items.length && !deployments.length) return null;
  return (
    <section className="panel" data-od-id="external-checks">
      <div className="panel-h">
        <h2>GitHub checks and deployments</h2>
      </div>
      {items.map((c) => (
        <div className="mainrow" key={`${c.kind}-${c.name}-${c.provider}`}>
          <span className={pill(c.status, c.conclusion)}>{word(c.status, c.conclusion)}</span>{" "}
          <LinkOut href={c.details_url ?? c.html_url}>{c.name}</LinkOut>
          <span className="m">{c.provider}</span>
        </div>
      ))}
      {deployments.map((d) => (
        <div className="mainrow" key={`${d.environment}-${d.provider}`}>
          <span className={pill(d.status)}>{word(d.status)}</span>{" "}
          <LinkOut href={d.environment_url ?? d.log_url}>{d.environment}</LinkOut>
          <span className="m">{d.provider}</span>
        </div>
      ))}
    </section>
  );
}

export function LinearIssues({ issues }: { issues?: Linear[] | null }) {
  if (!issues?.length) return null;
  return (
    <p className="muted" data-od-id="linear-issues">
      Linear:{" "}
      {issues.map((issue, i) => (
        <span key={issue.key}>
          {i ? ", " : ""}
          <a className="lnk" href={issue.url} target="_blank" rel="noopener noreferrer nofollow">
            {issue.key}
          </a>
        </span>
      ))}
    </p>
  );
}
