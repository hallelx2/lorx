"use client";
// The sidebar: home, the account's repositories (the one you are in is open, with its sections),
// then the pages about the whole account. What it lists comes from server/nav.ts.
import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import { actionsPath, crsPath, newRepoPath, repoPath, repoRulesPath, reviewRulesPath } from "@/lib/paths";
import type { NavData, NavRepo } from "../server/nav";
import { Ico, type Glyph } from "./Ico";
import { repoOf, sectionOf, type RepoRef, type Section } from "./nav";

const same = (a: RepoRef, b: RepoRef) => a.owner.toLowerCase() === b.owner.toLowerCase() && a.name.toLowerCase() === b.name.toLowerCase();

function Row({ href, icon, label, n, on }: { href: string; icon: Glyph; label: string; n?: number | null; on: boolean }) {
  return (
    <Link className={on ? "sb-row on" : "sb-row"} href={href} title={label} aria-current={on ? "page" : undefined}>
      <Ico n={icon} />
      <span className="lbl">{label}</span>
      {n ? <span className="n">{n}</span> : null}
    </Link>
  );
}

/** Open change requests of the repository you are in; null until known. Asked again on every page. */
function useOpenCrs(repo: RepoRef | null, pathname: string): number | null {
  const [open, setOpen] = useState<{ key: string; n: number } | null>(null);
  const key = repo ? `${repo.owner}/${repo.name}` : "";
  useEffect(() => {
    if (!key) return;
    let gone = false;
    const [owner, name] = key.split("/");
    api()
      .GET("/api/v1/repos/{owner}/{repo}/crs", { params: { path: { owner, repo: name }, query: { limit: 1 } } })
      .then(({ data }) => {
        if (!gone && data) setOpen({ key, n: Number(data.totals.open) });
      })
      .catch(() => {});
    return () => {
      gone = true;
    };
  }, [key, pathname]);
  return open?.key === key ? open.n : null;
}

function Tree({ repo, section, mine, crs }: { repo: RepoRef; section: Section; mine: boolean; crs: number | null }) {
  const { owner, name } = repo;
  const items: [Section, string, string, number | null][] = [
    ["code", "Code", repoPath(owner, name), null],
    ["crs", "Change requests", crsPath(owner, name), crs],
    ["runs", "Runs", actionsPath(owner, name), null],
    ["review", "Review rules", reviewRulesPath(owner, name), null],
  ];
  // Only a repository's owner can open its settings.
  if (mine) items.push(["settings", "Settings", repoRulesPath(owner, name), null]);
  return (
    <ul className="sb-tree">
      {items.map(([key, label, href, n]) => (
        <li key={key} className={key === section ? "on" : undefined}>
          <Link href={href} aria-current={key === section ? "page" : undefined}>
            {label}
            {n ? <span className="n">{n}</span> : null}
          </Link>
        </li>
      ))}
    </ul>
  );
}

const BAD = new Set(["failed", "error", "timed_out"]);

export function Sidebar({ username, nav }: { username?: string; nav: NavData | null }) {
  const pathname = usePathname();
  const here = repoOf(pathname);
  const crs = useOpenCrs(here, pathname);
  const repos: NavRepo[] = nav?.repos ?? [];
  // A repository that is not in the list (someone else's, or an older one) still gets its place.
  const rows = here && !repos.some((r) => same(r, here)) ? [{ ...here, defaultBranch: "", status: null }, ...repos] : repos;
  const mine = !!username && here?.owner.toLowerCase() === username.toLowerCase();
  return (
    <aside className="side" id="side" aria-label="Navigation">
      {username ? <Row href="/dashboard" icon="home" label="Home" on={pathname === "/dashboard"} /> : null}
      <div className="sb-sep" />
      {username || rows.length ? (
        <p className="sb-h">
          {username ? <Link href="/dashboard/repositories">Repositories</Link> : "Repository"}
          {username ? (
            <Link className="add" href={newRepoPath()} aria-label="New repository" title="New repository">
              +
            </Link>
          ) : null}
        </p>
      ) : null}
      {rows.map((r) => {
        const open = !!here && same(r, here);
        const word = r.status ? (BAD.has(r.status) ? "failing" : r.status) : "";
        return (
          <div key={`${r.owner}/${r.name}`}>
            <Link className={open ? "repo-row open" : "repo-row"} href={repoPath(r.owner, r.name)} title={`${r.owner}/${r.name}`} data-repo={`${r.owner}/${r.name}`}>
              <span className="sq" aria-hidden="true">
                {(r.name[0] ?? "?").toUpperCase()}
              </span>
              <span className="rl">{r.name}</span>
              {r.status ? (
                <span className={BAD.has(r.status) ? "dotst f" : r.status === "passed" ? "dotst" : "dotst w"} role="img" aria-label={`Last run on ${r.defaultBranch}: ${word}`} title={`Last run on ${r.defaultBranch}: ${word}`} />
              ) : null}
            </Link>
            {open ? <Tree repo={r} section={sectionOf(pathname)} mine={mine} crs={crs} /> : null}
          </div>
        );
      })}
      {nav && nav.total > repos.length ? (
        <Link className="sb-more" href="/dashboard/repositories">
          All {nav.total} repositories
        </Link>
      ) : null}
      {username ? (
        <>
          <div className="sb-sep" />
          <p className="sb-h">Workspace</p>
          <Row href="/actions" icon="runs" label="All runs" on={pathname === "/actions"} />
          <Row href="/settings/runners" icon="runner" label="Runners" n={nav?.runners} on={pathname === "/settings/runners"} />
          <Row href="/settings/integrations" icon="plug" label="Integrations" on={pathname.startsWith("/settings/integrations")} />
          <Row href="/settings/account" icon="gear" label="Settings" on={pathname === "/settings/account"} />
        </>
      ) : null}
      <div className="sb-foot">
        <div className="sb-cmd">
          <p>Same engine, locally</p>
          <code>
            <span>
              <i>$</i> bit run
            </span>
            <button type="button" data-copy="bit run" data-copy-msg="Command copied." aria-label="Copy bit run">
              <Ico n="copy" />
            </button>
          </code>
        </div>
      </div>
    </aside>
  );
}
