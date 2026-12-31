// A directory of the repository at a ref: its files with the last commit that touched each, and
// its README. On /{owner}/{repo} it is the repository's home, with what the repository is, how
// its default branch's last run went, and where it is linked.
import Link from "next/link";
import { Ico, type Glyph } from "@/module/app/components/Ico";
import { Strip, St, runKind } from "@/module/app/components/State";
import { ago as shortAgo } from "@/module/app/format";
import { blobPath, branchesPath, commitPath, repoGithubPath, runPath, treePath } from "@/lib/paths";
import type { Run } from "@/module/actions/format";
import type { Commit, Community, Repo, Stats, Tree, TreeEntry } from "../data.server";
import type { Rendered } from "../markdown.server";
import type { GithubLink } from "../settings.server";
import { ago, plural, stamp } from "../format";
import { CodePage } from "../components/CodePage";
import { Crumb, Refs, SigBadge, countLabel, historyHref, type RefMenu } from "../components/bits";
import { NoReadme } from "../components/NoReadme";
import { Outline } from "../components/Outline";

export type TreeViewProps = {
  repo: Repo;
  /** The ref as the URL names it (a branch, tag or sha). */
  gitRef: string;
  path: string;
  tree: Tree;
  /** The last commit that touched `path` (the tip, at the root). */
  lastCommit: Commit;
  stats: Stats | null;
  /** The README, licence, contributing guide, code of conduct and security policy (home only). */
  community?: Community | null;
  menu: RefMenu;
  /** The README, rendered and sanitised on the server. */
  readme?: Rendered;
  /** Link for the Compare button. */
  compareHref: string;
  /** True on /{owner}/{repo}: the repository's home, with its About panel. */
  home: boolean;
  /** Whether `gitRef` is a branch: only a branch can take a new commit from the web. */
  isBranch?: boolean;
  /** The default branch's latest run (home only). */
  lastRun?: Run | null;
  /** The linked GitHub repository, for those who may see it (home only). */
  github?: GithubLink | null;
};

const ICON: Record<string, Glyph> = { dir: "folder", file: "file", symlink: "link", submodule: "link" };

function entryHref(repo: Repo, gitRef: string, e: TreeEntry): string | null {
  const o = repo.owner.username;
  if (e.kind === "dir") return treePath(o, repo.name, gitRef, e.path);
  if (e.kind === "submodule") return null;
  return blobPath(o, repo.name, gitRef, e.path);
}

/** The top three languages keep the design's colours; the rest are "Other". */
function languageBands(stats: Stats) {
  const colours = ["var(--ink)", "var(--green)", "var(--amber)"];
  const top = stats.languages.slice(0, 3).map((l, i) => ({ name: l.name, percent: l.percent, colour: colours[i] }));
  const rest = stats.languages.slice(3).reduce((s, l) => s + l.percent, 0);
  if (rest > 0.05) top.push({ name: "Other", percent: Math.round(rest * 10) / 10, colour: "var(--line)" });
  return top;
}

function Listing({ repo, gitRef, path, tree, lastCommit, stats, menu, compareHref, isBranch }: TreeViewProps) {
  const o = repo.owner.username;
  const n = repo.name;
  const parent = path.split("/").slice(0, -1).join("/");
  const entries = [...tree.entries].sort((a, b) => Number(b.kind === "dir") - Number(a.kind === "dir") || a.name.localeCompare(b.name));
  return (
    <div className="panel" data-od-id="file-browser">
      <div className="panel-h tree-h">
        <Refs menu={menu} />
        <span className="mono tip ell">
          <Link href={commitPath(o, n, lastCommit.sha)} title={`${lastCommit.summary}\n${lastCommit.author.name}`}>
            {lastCommit.short_sha} · {lastCommit.summary}
          </Link>{" "}
          ·{" "}
          <time dateTime={lastCommit.author.at} title={stamp(lastCommit.author.at)}>
            {ago(lastCommit.author.at)}
          </time>
        </span>
        <SigBadge commit={lastCommit} />
        <div className="r">
          <span className="mono" data-refcount="">
            <Link href={historyHref(o, n, gitRef, path)}>{path ? "History" : countLabel(stats?.commits)}</Link>
            {!path && stats ? (
              <>
                {" · "}
                <Link href={branchesPath(o, n)}>{plural(stats.branches, "branch", "branches")}</Link>
              </>
            ) : null}
          </span>
          {isBranch && gitRef !== repo.default_branch ? (
            <Link className="btn ghost sm" href={compareHref}>
              Compare
            </Link>
          ) : null}
        </div>
      </div>
      <table className="ledger files" aria-label="Files">
        <tbody>
          {path ? (
            <tr>
              <td className="fi">
                <Ico n="folder" />
              </td>
              <td className="t" colSpan={3}>
                <Link href={treePath(o, n, gitRef, parent)} aria-label="Parent directory">
                  ..
                </Link>
              </td>
            </tr>
          ) : null}
          {entries.map((e) => {
            const href = entryHref(repo, gitRef, e);
            const lc = e.last_commit;
            return (
              <tr key={e.path} data-entry={e.kind}>
                <td className="fi">
                  <Ico n={ICON[e.kind] ?? "file"} />
                </td>
                <td className="t">
                  {href ? (
                    <Link href={href} title={e.name}>
                      {e.name}
                    </Link>
                  ) : (
                    <span title={`Submodule at ${e.sha.slice(0, 7)}`}>
                      {e.name} <span className="m">@ {e.sha.slice(0, 7)}</span>
                    </span>
                  )}
                </td>
                <td className="m hide-m">
                  {lc ? (
                    <Link prefetch={false} href={commitPath(o, n, lc.sha)} title={lc.summary}>
                      {lc.summary}
                    </Link>
                  ) : null}
                </td>
                <td className="num">
                  {lc ? (
                    <time dateTime={lc.at} title={stamp(lc.at)}>
                      {shortAgo(lc.at)}
                    </time>
                  ) : null}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {!entries.length ? <p className="code-empty">This directory is empty.</p> : null}
    </div>
  );
}

function Readme({ repo, gitRef, path, tree, readme, isBranch }: TreeViewProps) {
  const o = repo.owner.username;
  if (!tree.readme) {
    if (path) return null;
    return (
      <NoReadme owner={o} repo={repo.name} description={repo.description} branch={isBranch ? gitRef : null} canPush={repo.viewer.can.includes("push")} />
    );
  }
  const file = tree.readme.path.split("/").pop();
  const href = blobPath(o, repo.name, gitRef, tree.readme.path);
  if (!readme)
    // There, but not shown (binary, or too large to render): say so rather than vanish.
    return (
      <section className="panel" data-od-id="readme" data-readme-unshown="" id="readme" style={{ marginTop: "18px" }}>
        <div className="panel-h">
          <Ico n="file" />
          <h2>{file}</h2>
        </div>
        <p className="code-empty">
          {tree.readme.unshown === "too_large"
            ? "This README is too large to show here. "
            : tree.readme.unshown === "symlink"
              ? "This README is a link to another file. "
              : "This README can't be shown here. "}
          <Link href={href}>Open the file</Link>
          {" to read it."}
        </p>
      </section>
    );
  const sections = readme.toc.filter((t) => t.depth === 2);
  const outline = sections.length > 1;
  return (
    <div className={outline ? "rd-wrap" : "rd-wrap solo"}>
      <section className="panel raised rd-panel" data-od-id="readme" data-readme="" id="readme">
        <div className="panel-h">
          <Ico n="file" />
          <h2>{file}</h2>
          <span className="mono tip">
            {sections.length ? `${plural(sections.length, "section")} · ` : ""}
            {readme.minutes} min read
          </span>
          <div className="r">
            <Link className="btn ghost sm" href={href}>
              Open file
            </Link>
          </div>
        </div>
        <article className="rd md prose" dangerouslySetInnerHTML={{ __html: readme.html }} />
      </section>
      {outline ? <Outline entries={readme.toc} /> : null}
    </div>
  );
}

function About({ repo, gitRef, tree, stats, community, lastRun, github }: TreeViewProps) {
  const o = repo.owner.username;
  const n = repo.name;
  const bands = stats ? languageBands(stats) : [];
  const files: [Glyph, string, string, string][] = [];
  if (community?.contributing) files.push(["book", "Contributing", community.contributing.path, "contributing"]);
  if (community?.code_of_conduct) files.push(["user", "Code of conduct", community.code_of_conduct.path, "code_of_conduct"]);
  if (community?.security) files.push(["shield", "Security policy", community.security.path, "security"]);
  return (
    <aside className="stack" aria-label="About this repository" data-od-id="repo-about">
      <div className="panel about">
        <p className="eyebrow">About</p>
        {repo.description ? (
          <p className="about-p">{repo.description}</p>
        ) : (
          <p className="about-p" data-no-description="">
            No description yet.
          </p>
        )}
        <p className="mono about-m">
          {community?.license ? (
            <Link
              href={blobPath(o, n, gitRef, community.license.path)}
              data-license={community.license.spdx_id ?? "other"}
              title={community.license.spdx_id ? community.license.name : "A licence Lorx does not recognise"}
            >
              {community.license.spdx_id ?? "Licence"}
            </Link>
          ) : null}
          {stats?.tags ? <Link href={`${branchesPath(o, n)}?kind=tag`}>{plural(stats.tags, "tag")}</Link> : null}
          {!tree.readme ? <span data-no-readme="">No README</span> : null}
        </p>
        {bands.length ? (
          <>
            <div className="lang" role="img" aria-label={bands.map((b) => `${b.name} ${b.percent}%`).join(", ")}>
              {bands.map((b) => (
                <i key={b.name} style={{ width: `${b.percent}%`, background: b.colour }}></i>
              ))}
            </div>
            <p className="lang-l">
              {bands.map((b) => (
                <span key={b.name}>
                  <i style={{ background: b.colour }}></i>
                  {b.name} {b.percent.toFixed(1)}%
                </span>
              ))}
            </p>
          </>
        ) : null}
      </div>
      {lastRun || github || files.length ? (
        <div className="panel">
          {lastRun ? (
            <Link className="mainrow" href={runPath(o, n, lastRun.number)} data-last-run={lastRun.status}>
              <St kind={runKind(lastRun)} />
              Last run on {repo.default_branch}
              <span className="m">
                <Strip run={lastRun} />
              </span>
            </Link>
          ) : null}
          {github ? (
            <Link className="mainrow" href={repoGithubPath(o, n)}>
              <Ico n="github" />
              {github.full_name}
              <span className="m">{github.enabled ? "linked" : "paused"}</span>
            </Link>
          ) : null}
          {files.map(([icon, label, path, key]) => (
            <Link className="mainrow" key={key} href={blobPath(o, n, gitRef, path)} data-community={key}>
              <Ico n={icon} />
              {label}
            </Link>
          ))}
        </div>
      ) : null}
    </aside>
  );
}

export function TreeView(p: TreeViewProps) {
  return (
    <CodePage repo={p.repo}>
      {p.path ? (
        <div style={{ marginBottom: "14px" }}>
          <Crumb owner={p.repo.owner.username} repo={p.repo.name} gitRef={p.gitRef} path={p.path} />
        </div>
      ) : null}
      {p.home ? (
        <div className="cols w300">
          <Listing {...p} />
          <About {...p} />
        </div>
      ) : (
        <Listing {...p} />
      )}
      <Readme {...p} />
    </CodePage>
  );
}
