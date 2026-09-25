// The design's repo header (components/RepoHeader.tsx) for a real repository: its owner, name,
// visibility and clone URLs from the API, and only the tabs that lead somewhere real. Watch,
// star and fork have no API yet, so they are left out rather than shown with made-up counts.
// The clone menu's tabs and copy button are the shared app behaviours (data-clone-tabs,
// data-copy-from), as in the design.
import Link from "next/link";
import { Icon } from "@/module/app/components/Icon";
import { crsPath, profilePath, repoPath } from "@/lib/paths";
import type { Repo } from "../types";
import { Initial } from "./Avatar";

type Props = { repo: Repo; rtab: "code" | "crs"; openCount?: number };

export function LiveRepoHeader({ repo, rtab, openCount }: Props) {
  const owner = repo.owner.username;
  const clone = [
    ["HTTPS", repo.clone_urls.https],
    ...(repo.clone_urls.ssh ? [["SSH", repo.clone_urls.ssh]] : []),
    ["bit", `bit clone ${repo.full_name}`],
  ] as const;
  const tabs: [string, string, string, string, number?][] = [
    ["code", "Code", repoPath(owner, repo.name), "i-code"],
    ["crs", "Change requests", crsPath(owner, repo.name), "i-cr", openCount],
  ];
  return (
    <div className="rhead" data-od-id="repo-header">
      <div className="wrap">
        <div className="rhead-top">
          <div className="rname">
            <Initial name={owner} size={28} radius={8} />
            <Link href={profilePath(owner)} className="own">
              {owner}
            </Link>
            <span className="sl">/</span>
            <Link href={repoPath(owner, repo.name)}>
              <b>{repo.name}</b>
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
              <div className="menu" id="m-clone" hidden style={{ minWidth: "400px", padding: "14px" }}>
                <div className="seg2" role="tablist" data-clone-tabs="" style={{ marginBottom: "12px" }}>
                  {clone.map(([label, v], i) => (
                    <button key={label} role="tab" aria-selected={i === 0} data-v={v}>
                      {label}
                    </button>
                  ))}
                </div>
                <div style={{ display: "flex", gap: "8px" }}>
                  <input className="inp mono" readOnly data-clone-v="" defaultValue={clone[0][1]} aria-label="Clone URL" />
                  <button className="icon-btn sm" data-copy-from="[data-clone-v]" aria-label="Copy" style={{ boxShadow: "inset 0 0 0 1px var(--line)", width: "40px", height: "40px" }}>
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
          {tabs.map(([k, t, h, ic, n]) => (
            <Link key={k} href={h} aria-current={rtab === k ? "page" : undefined}>
              <Icon id={ic} />
              {t}
              {n ? <span className="n">{n}</span> : null}
            </Link>
          ))}
        </nav>
      </div>
    </div>
  );
}
