// Small server-rendered pieces shared by the repository pages.
import Link from "next/link";
import { Icon } from "@/module/app/components/Icon";
import { commitPath, commitsPath, treePath } from "@/lib/paths";
import type { Commit } from "../data.server";
import { ago, plural, stamp } from "../format";
import { RefPicker, type RefItem } from "./RefPicker";

export type RefMenu = { current: string; branches: RefItem[]; tags: RefItem[]; allBranchesHref: string };

/** The toolbar's path: repo / dir / dir / name, every part but the last a link. */
export function Crumb({ owner, repo, gitRef, path, leafIsFile }: { owner: string; repo: string; gitRef: string; path: string; leafIsFile?: boolean }) {
  const parts = path ? path.split("/") : [];
  return (
    <div className="crumb" data-crumb="">
      <Link href={treePath(owner, repo, gitRef)}>{repo}</Link>
      {parts.map((p, i) => {
        const upTo = parts.slice(0, i + 1).join("/");
        const last = i === parts.length - 1;
        return (
          <span key={upTo} style={{ display: "contents" }}>
            <span className="sl">/</span>
            {last ? <b>{p}</b> : <Link href={treePath(owner, repo, gitRef, upTo)}>{p}</Link>}
          </span>
        );
      })}
      {leafIsFile && parts.length ? (
        <button className="icon-btn sm" data-copy={path} data-copy-msg="Path copied." aria-label="Copy the path">
          <Icon id="d-copy" />
        </button>
      ) : null}
    </div>
  );
}

/** The design's toolbar: ref switcher, path, and what sits on the right. */
export function Toolbar({ menu, children, right }: { menu: RefMenu; children?: React.ReactNode; right?: React.ReactNode }) {
  return (
    <div className="toolbar" data-od-id="repo-toolbar">
      <RefPicker current={menu.current} branches={menu.branches} tags={menu.tags} allBranchesHref={menu.allBranchesHref} />
      {children}
      {right ? <div style={{ marginLeft: "auto", display: "flex", gap: "8px", flexWrap: "wrap" }}>{right}</div> : null}
    </div>
  );
}

/** Verified / Unverified, when the commit is signed at all. */
export function SigBadge({ commit }: { commit: Commit }) {
  const s = commit.signature;
  if (!s) return null;
  return s.verified ? (
    <span className="vbadge" title={`Signed by ${s.signer ?? "a known key"}${s.key_fingerprint ? ` (${s.key_fingerprint})` : ""}`}>
      <Icon id="d-shield" />
      Verified
    </span>
  ) : (
    <span className="vbadge no" title={`Signed with ${s.format}, not verified: ${s.reason.replace(/_/g, " ")}`}>
      Unverified
    </span>
  );
}

/** The design's last-commit bar (.lastc) at the top of a listing or file. */
export function LastCommitBar({
  owner,
  repo,
  commit,
  historyHref,
  historyLabel,
}: {
  owner: string;
  repo: string;
  commit: Commit;
  historyHref: string;
  historyLabel: string;
}) {
  return (
    <div className="lastc">
      <Icon id="i-commit" />
      <div className="msg">
        <b title={commit.author.email}>{commit.author.name}</b>
        <Link href={commitPath(owner, repo, commit.sha)} title={commit.summary}>
          {commit.summary}
        </Link>
      </div>
      <div className="r">
        <SigBadge commit={commit} />
        <Link href={commitPath(owner, repo, commit.sha)}>
          <code>{commit.short_sha}</code>
        </Link>
        <time dateTime={commit.author.at} title={stamp(commit.author.at)}>
          {ago(commit.author.at)}
        </time>
        <Link href={historyHref}>
          <Icon id="d-history" /> {historyLabel}
        </Link>
      </div>
    </div>
  );
}

/** "History" for a path: the commits page at `ref`, narrowed to `path`. */
export function historyHref(owner: string, repo: string, ref: string, path?: string): string {
  return commitsPath(owner, repo, ref) + (path ? `?path=${encodeURIComponent(path)}` : "");
}

export function countLabel(n: number | undefined, fallback = "History"): string {
  return n === undefined ? fallback : plural(n, "commit");
}

