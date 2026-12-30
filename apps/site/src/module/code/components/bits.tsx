// Small server-rendered pieces shared by the repository pages.
import Link from "next/link";
import { Ico } from "@/module/app/components/Ico";
import { commitsPath, treePath } from "@/lib/paths";
import type { Commit } from "../data.server";
import { plural } from "../format";
import { RefPicker, type RefItem } from "./RefPicker";

export type RefMenu = { current: string; branches: RefItem[]; tags: RefItem[]; allBranchesHref: string };

/** Where you are in the tree: repo / dir / dir / name, every part but the last a link. */
export function Crumb({ owner, repo, gitRef, path }: { owner: string; repo: string; gitRef: string; path: string }) {
  const parts = path.split("/");
  return (
    <div className="crumb-path" data-crumb="">
      <Link href={treePath(owner, repo, gitRef)}>{repo}</Link>
      {parts.map((p, i) => (
        <span key={i} style={{ display: "contents" }}>
          <em>/</em>
          {i === parts.length - 1 ? <b>{p}</b> : <Link href={treePath(owner, repo, gitRef, parts.slice(0, i + 1).join("/"))}>{p}</Link>}
        </span>
      ))}
      <button type="button" className="iconbtn" data-copy={path} data-copy-msg="Path copied." aria-label="Copy the path">
        <Ico n="copy" />
      </button>
    </div>
  );
}

export function Refs({ menu }: { menu: RefMenu }) {
  return <RefPicker current={menu.current} branches={menu.branches} tags={menu.tags} allBranchesHref={menu.allBranchesHref} />;
}

/** The first letter of a commit's author, as the design draws people. */
export function Av({ name, size = 24 }: { name: string; size?: number }) {
  return (
    <span className="av" aria-hidden="true" style={{ width: size, height: size, fontSize: Math.round(size * 0.46) }}>
      {(name.trim()[0] ?? "?").toUpperCase()}
    </span>
  );
}

/** "signed" / "unverified", when the commit is signed at all. */
export function SigBadge({ commit }: { commit: Pick<Commit, "signature"> }) {
  const s = commit.signature;
  if (!s) return null;
  return s.verified ? (
    <span className="sig" title={`Signed by ${s.signer ?? "a known key"}${s.key_fingerprint ? ` (${s.key_fingerprint})` : ""}, verified`}>
      signed
    </span>
  ) : (
    <span className="sig no" title={`Signed with ${s.format}, not verified: ${s.reason.replace(/_/g, " ")}`}>
      unverified
    </span>
  );
}

/** "History" for a path: the commits page at `ref`, narrowed to `path`. */
export function historyHref(owner: string, repo: string, ref: string, path?: string): string {
  return commitsPath(owner, repo, ref) + (path ? `?path=${encodeURIComponent(path)}` : "");
}

export function countLabel(n: number | undefined, fallback = "History"): string {
  return n === undefined ? fallback : plural(n, "commit");
}
