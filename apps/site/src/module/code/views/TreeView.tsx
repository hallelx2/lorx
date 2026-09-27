import Link from "next/link";
import { Icon } from "@/module/app/components/Icon";
import { blobPath, branchesPath, commitPath, treePath } from "@/lib/paths";
import type { Commit, Community, Repo, Stats, Tree, TreeEntry } from "../data.server";
import { ago, plural, stamp } from "../format";
import { CodePage } from "../components/CodePage";
import { Crumb, LastCommitBar, Toolbar, countLabel, historyHref, type RefMenu } from "../components/bits";
import { NoReadme } from "../components/NoReadme";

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
  readmeHtml?: string;
  /** Link for the Compare button. */
  compareHref: string;
  /** True on /{owner}/{repo}: the repository's home, with its About panel. */
  home: boolean;
  /** Whether `gitRef` is a branch: only a branch can take a new commit from the web. */
  isBranch?: boolean;
};

const ICON: Record<string, string> = { dir: "d-folder", file: "d-file", symlink: "d-link", submodule: "i-repo" };

function entryHref(repo: Repo, gitRef: string, e: TreeEntry): string | null {
  const o = repo.owner.username;
  if (e.kind === "dir") return treePath(o, repo.name, gitRef, e.path);
  if (e.kind === "submodule") return null;
  return blobPath(o, repo.name, gitRef, e.path);
}

/** The top three languages keep the design's colours; the rest are "Other". */
function languageBands(stats: Stats) {
  const colours = ["var(--fg)", "var(--muted)", "var(--tint-2)"];
  const top = stats.languages.slice(0, 3).map((l, i) => ({ name: l.name, percent: l.percent, colour: colours[i] }));
  const rest = stats.languages.slice(3).reduce((s, l) => s + l.percent, 0);
  if (rest > 0.05) top.push({ name: "Other", percent: Math.round(rest * 10) / 10, colour: "var(--line)" });
  return top;
}

export function TreeView({ repo, gitRef, path, tree, lastCommit, stats, community, menu, readmeHtml, compareHref, home, isBranch }: TreeViewProps) {
  const o = repo.owner.username;
  const parent = path.split("/").slice(0, -1).join("/");
  const entries = [...tree.entries].sort((a, b) => Number(b.kind === "dir") - Number(a.kind === "dir") || a.name.localeCompare(b.name));
  const bands = stats ? languageBands(stats) : [];
  const listing = (
    <div style={{ minWidth: 0 }}>
      <Toolbar
        menu={menu}
        right={
          <>
            <Link href={historyHref(o, repo.name, gitRef, path)} className="btn btn-ghost btn-s">
              <Icon id="d-history" />
              History
            </Link>
            <Link href={compareHref} className="btn btn-ghost btn-s">
              <Icon id="i-cr" />
              Compare
            </Link>
          </>
        }
      >
        {path ? <Crumb owner={o} repo={repo.name} gitRef={gitRef} path={path} /> : null}
        {!path && stats ? (
          <span className="muted hide-s" style={{ fontSize: "13.5px", marginLeft: "4px" }} data-refcount="">
            <Link href={branchesPath(o, repo.name)}>{plural(stats.branches, "branch", "branches")}</Link>
            {" · "}
            <Link href={`${branchesPath(o, repo.name)}?kind=tag`}>{plural(stats.tags, "tag")}</Link>
          </span>
        ) : null}
      </Toolbar>

      <section className="box" data-od-id="file-browser" style={{ overflow: "hidden" }}>
        <LastCommitBar
          owner={o}
          repo={repo.name}
          commit={lastCommit}
          historyHref={historyHref(o, repo.name, gitRef, path)}
          historyLabel={!path ? countLabel(stats?.commits) : "History"}
        />
        <div className="ftree" role="list">
          {path ? (
            <Link href={treePath(o, repo.name, gitRef, parent)} className="frow" role="listitem" aria-label="Parent directory">
              <span></span>
              <span className="muted">..</span>
              <span></span>
              <span></span>
            </Link>
          ) : null}
          {entries.map((e) => {
            const href = entryHref(repo, gitRef, e);
            const lc = e.last_commit;
            return (
              <div className="frow" role="listitem" key={e.path}>
                <Icon id={ICON[e.kind] ?? "d-file"} />
                {href ? (
                  <Link href={href} className="fname" title={e.name}>
                    {e.name}
                  </Link>
                ) : (
                  <span className="fname" title={`Submodule at ${e.sha.slice(0, 7)}`}>
                    {e.name} <span className="muted">@ {e.sha.slice(0, 7)}</span>
                  </span>
                )}
                {lc ? (
                  <Link href={commitPath(o, repo.name, lc.sha)} className="msg" title={lc.summary}>
                    {lc.summary}
                  </Link>
                ) : (
                  <span className="msg"></span>
                )}
                {lc ? (
                  <time dateTime={lc.at} title={stamp(lc.at)}>
                    {ago(lc.at).replace(/ ago$/, "")}
                  </time>
                ) : (
                  <time></time>
                )}
              </div>
            );
          })}
          {!entries.length ? <p className="code-empty">This directory is empty.</p> : null}
        </div>
      </section>

      {readmeHtml !== undefined && tree.readme ? (
        <section className="box" data-od-id="readme" data-readme="" id="readme" style={{ marginTop: "20px" }}>
          <div className="readme-h">
            <Icon id="i-doc" />
            <Link href={blobPath(o, repo.name, gitRef, tree.readme.path)}>{tree.readme.path.split("/").pop()}</Link>
          </div>
          <div className="readme-b prose" dangerouslySetInnerHTML={{ __html: readmeHtml }} />
        </section>
      ) : tree.readme ? (
        // There, but not shown (binary, or too large to render): say so rather than vanish.
        <section className="box" data-od-id="readme" data-readme-unshown="" id="readme" style={{ marginTop: "20px" }}>
          <div className="readme-h">
            <Icon id="i-doc" />
            <Link href={blobPath(o, repo.name, gitRef, tree.readme.path)}>{tree.readme.path.split("/").pop()}</Link>
          </div>
          <p style={{ padding: "22px 20px", fontSize: "14px", color: "var(--muted)" }}>
            {tree.readme.unshown === "too_large"
              ? "This README is too large to show here. "
              : tree.readme.unshown === "symlink"
                ? "This README is a link to another file. "
                : "This README can't be shown here. "}
            <Link href={blobPath(o, repo.name, gitRef, tree.readme.path)}>Open the file</Link>
            {" to read it."}
          </p>
        </section>
      ) : !path ? (
        <NoReadme
          owner={o}
          repo={repo.name}
          description={repo.description}
          branch={isBranch ? gitRef : null}
          canPush={repo.viewer.can.includes("push")}
        />
      ) : null}
    </div>
  );

  if (!home) return <CodePage repo={repo}>{listing}</CodePage>;

  return (
    <CodePage repo={repo}>
      <div className="split-r">
        {listing}
        <aside className="meta-side sticky" aria-label="About this repository" data-od-id="repo-about">
          <section>
            <h3>About</h3>
            {repo.description ? (
              <p className="about-p">{repo.description}</p>
            ) : (
              <p className="about-p muted" data-no-description="">
                No description, website, or topics provided.
              </p>
            )}
            <div className="clone-in">
              <input className="inp mono" readOnly defaultValue={repo.clone_urls.https} aria-label="HTTPS clone URL" id="about-clone" />
              <button className="icon-btn sm" data-copy-from="#about-clone" aria-label="Copy the clone URL" style={{ boxShadow: "inset 0 0 0 1px var(--line)", width: "36px", height: "36px" }}>
                <Icon id="d-copy" />
              </button>
            </div>
          </section>
          <section>
            <div className="stats">
              {tree.readme ? (
                <a href="#readme">
                  <Icon id="i-doc" />
                  Readme
                </a>
              ) : (
                <a href="#readme" className="muted" data-no-readme="">
                  <Icon id="i-doc" />
                  No README
                </a>
              )}
              {community?.license ? (
                <Link
                  href={blobPath(o, repo.name, gitRef, community.license.path)}
                  data-license={community.license.spdx_id ?? "other"}
                  title={community.license.spdx_id ? community.license.name : "A licence Lorx does not recognise"}
                >
                  <Icon id="d-scale" />
                  {community.license.spdx_id ? `${community.license.spdx_id} license` : "View license"}
                </Link>
              ) : null}
              {community?.code_of_conduct ? (
                <Link href={blobPath(o, repo.name, gitRef, community.code_of_conduct.path)} data-community="code_of_conduct">
                  <Icon id="d-heart" />
                  Code of conduct
                </Link>
              ) : null}
              {community?.contributing ? (
                <Link href={blobPath(o, repo.name, gitRef, community.contributing.path)} data-community="contributing">
                  <Icon id="d-book-open" />
                  Contributing
                </Link>
              ) : null}
              {community?.security ? (
                <Link href={blobPath(o, repo.name, gitRef, community.security.path)} data-community="security">
                  <Icon id="d-shield" />
                  Security policy
                </Link>
              ) : null}
              {stats ? (
                <>
                  <Link href={historyHref(o, repo.name, gitRef)}>
                    <Icon id="d-history" />
                    <b>{stats.commits.toLocaleString("en-US")}</b> {stats.commits === 1 ? "commit" : "commits"}
                  </Link>
                  <Link href={branchesPath(o, repo.name)}>
                    <Icon id="i-branch" />
                    <b>{stats.branches.toLocaleString("en-US")}</b> {stats.branches === 1 ? "branch" : "branches"}
                  </Link>
                  <Link href={`${branchesPath(o, repo.name)}?kind=tag`}>
                    <Icon id="d-tag" />
                    <b>{stats.tags.toLocaleString("en-US")}</b> {stats.tags === 1 ? "tag" : "tags"}
                  </Link>
                </>
              ) : null}
              <span style={{ display: "flex", alignItems: "center", gap: "10px", color: "var(--ink-2)" }}>
                <Icon id={repo.visibility === "private" ? "d-lock" : "i-eye"} />
                {repo.visibility === "private" ? "Private" : "Public"}
              </span>
            </div>
          </section>
          {bands.length ? (
            <section>
              <h3>Languages</h3>
              <div className="lang" role="img" aria-label={bands.map((b) => `${b.name} ${b.percent}%`).join(", ")}>
                {bands.map((b) => (
                  <i key={b.name} style={{ width: `${b.percent}%`, background: b.colour }}></i>
                ))}
              </div>
              <div className="lang-l">
                {bands.map((b) => (
                  <div key={b.name}>
                    <i style={{ background: b.colour }}></i>
                    {b.name}
                    <span>{b.percent.toFixed(1)}%</span>
                  </div>
                ))}
              </div>
            </section>
          ) : null}
        </aside>
      </div>
    </CodePage>
  );
}
