import Link from "next/link";
import { Icon } from "@/module/app/components/Icon";
import { actionsPath, crsPath, profilePath, repoPath, repoRulesPath } from "@/lib/paths";
import type { Repo } from "../data.server";

type Props = { repo: Repo; tab: "code" | "crs" | "actions" | "settings" };

/**
 * The design's repository header (components/RepoHeader.tsx, from js/app.js), for a real
 * repository: its owner and name, visibility, and clone URLs from the API. The design's star,
 * watch and fork counters are left out: the API has no stars, watchers or forks yet.
 * The clone tabs and copy button are wired by behaviors/app.ts (data-clone-tabs, data-copy-from).
 */
export function CodeRepoHeader({ repo, tab }: Props) {
  const { owner, name, clone_urls } = repo;
  const clones: [string, string][] = [["HTTPS", clone_urls.https]];
  if (clone_urls.ssh) clones.push(["SSH", clone_urls.ssh]);
  clones.push(["bit", `bit clone ${repo.full_name}`]);
  return (
    <div className="rhead" data-od-id="repo-header">
      <div className="wrap">
        <div className="rhead-top">
          <div className="rname">
            <span className="av">
              <Icon id="i-repo" />
            </span>
            <Link href={profilePath(owner.username)} className="own">
              {owner.username}
            </Link>
            <span className="sl">/</span>
            <Link href={repoPath(owner.username, name)}>
              <b>{name}</b>
            </Link>
            <span className="lb">{repo.visibility === "private" ? "Private" : "Public"}</span>
          </div>
          <div className="rhead-acts">
            <div className="dd">
              <button className="btn btn-dark btn-xs" data-dd="m-clone" aria-expanded="false">
                <Icon id="i-code" />
                Clone
                <Icon id="d-chev-d" />
              </button>
              <div className="menu" id="m-clone" hidden style={{ minWidth: "min(400px, calc(100vw - 32px))", padding: "14px" }}>
                <div className="seg2" role="tablist" data-clone-tabs="" style={{ marginBottom: "12px" }}>
                  {clones.map(([label, v], i) => (
                    <button key={label} role="tab" aria-selected={i === 0} data-v={v}>
                      {label}
                    </button>
                  ))}
                </div>
                <div style={{ display: "flex", gap: "8px" }}>
                  <input className="inp mono" readOnly data-clone-v="" defaultValue={clone_urls.https} aria-label="Clone URL" />
                  <button
                    className="icon-btn sm"
                    data-copy-from="[data-clone-v]"
                    aria-label="Copy"
                    style={{ boxShadow: "inset 0 0 0 1px var(--line)", width: "40px", height: "40px" }}
                  >
                    <Icon id="d-copy" />
                  </button>
                </div>
                <p className="muted" style={{ fontSize: "12.5px", marginTop: "10px" }}>
                  It&apos;s plain git. Any client works; bit adds CI and review before you push.
                </p>
              </div>
            </div>
          </div>
        </div>
        <nav className="rtabs" aria-label="Repository">
          <Link href={repoPath(owner.username, name)} aria-current={tab === "code" ? "page" : undefined}>
            <Icon id="i-code" />
            Code
          </Link>
          <Link href={crsPath(owner.username, name)} aria-current={tab === "crs" ? "page" : undefined}>
            <Icon id="i-cr" />
            Change requests
          </Link>
          <Link href={actionsPath(owner.username, name)} aria-current={tab === "actions" ? "page" : undefined}>
            <Icon id="i-actions" />
            Actions
          </Link>
          {repo.viewer.can.includes("admin") ? (
            <Link href={repoRulesPath(owner.username, name)} aria-current={tab === "settings" ? "page" : undefined} data-settings-tab="">
              <Icon id="d-gear" />
              Settings
            </Link>
          ) : null}
        </nav>
      </div>
    </div>
  );
}
