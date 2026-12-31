// The head every repository page shares: owner and name, how to clone it, and its tabs. Only
// what the API knows: no stars, watchers, forks or issues, and no counts it does not return.
import { ScrollNav } from "@/module/app/components/ScrollNav";
import Link from "next/link";
import { Suspense } from "react";
import { actionsPath, crsPath, profilePath, repoPath, repoRulesPath, reviewRulesPath } from "@/lib/paths";
import { Ico, type Glyph } from "@/module/app/components/Ico";
import { openCrCount, type Repo } from "../data.server";

export type RepoTab = "code" | "crs" | "actions" | "review" | "settings";

export function cloneChoices(repo: Repo): [label: string, command: string][] {
  const { https, ssh } = repo.clone_urls;
  return [["HTTPS", https], ...(ssh ? [["SSH", ssh] as [string, string]] : []), ["bit", `bit clone ${repo.full_name}`]];
}

/** The clone address, with its HTTPS, SSH and bit forms (wired by behaviors/app.ts). */
export function Clone({ repo }: { repo: Repo }) {
  const choices = cloneChoices(repo);
  return (
    <div className="clone" data-od-id="clone">
      <span className="seg" role="tablist" aria-label="How to clone" data-clone-tabs="">
        {choices.map(([label, v], i) => (
          <button type="button" role="tab" key={label} className={i ? undefined : "on"} aria-selected={i === 0} data-v={v}>
            {label}
          </button>
        ))}
      </span>
      <div className="code">
        <span className="ell" data-clone-v="">
          {choices[0][1].replace(/^https?:\/\//, "")}
        </span>
        <button type="button" className="cp" data-clone-copy="" data-copy={choices[0][1]} data-copy-msg="Clone address copied.">
          Copy
        </button>
      </div>
    </div>
  );
}

async function OpenCrs({ repo }: { repo: Repo }) {
  const n = await openCrCount(repo.owner.username, repo.name);
  return n ? <span className="n">{n}</span> : null;
}

export function RepoHead({ repo, tab, openCrs }: { repo: Repo; tab: RepoTab; openCrs?: number }) {
  const owner = repo.owner.username;
  const n = openCrs;
  const tabs: [RepoTab, string, Glyph, string][] = [
    ["code", "Code", "file", repoPath(owner, repo.name)],
    ["crs", "Change requests", "cr", crsPath(owner, repo.name)],
    ["actions", "Runs", "runs", actionsPath(owner, repo.name)],
    ["review", "Review rules", "shield", reviewRulesPath(owner, repo.name)],
  ];
  if (repo.viewer.can.includes("admin")) tabs.push(["settings", "Settings", "gear", repoRulesPath(owner, repo.name)]);
  return (
    <>
      <div className="ph" data-od-id="repo-header">
        <div>
          <p className="eyebrow">
            <Link href={profilePath(owner)}>{owner}</Link> /
          </p>
          <h1>
            <Link href={repoPath(owner, repo.name)}>{repo.name}</Link>
            {repo.visibility === "private" ? <span className="pill vis">private</span> : null}
          </h1>
        </div>
        <div className="acts">
          <Clone repo={repo} />
        </div>
      </div>
      <ScrollNav current={tab} className="tabs" aria-label="Repository">
        {tabs.map(([k, label, icon, href]) => (
          <Link key={k} href={href} className={k === tab ? "on" : undefined} aria-current={k === tab ? "page" : undefined} data-tab={k}>
            <Ico n={icon} />
            {label}
            {k !== "crs" ? null : n !== undefined ? (
              n ? (
                <span className="n">{n}</span>
              ) : null
            ) : (
              <Suspense fallback={null}>
                <OpenCrs repo={repo} />
              </Suspense>
            )}
          </Link>
        ))}
      </ScrollNav>
    </>
  );
}
