"use client";
// The top bar: the brand and workspace over the sidebar; then collapse, where you are, search,
// New and your account. On a phone it shrinks to the mark, the crumbs, search and the menu.
import Link from "next/link";
import { usePathname, useSearchParams } from "next/navigation";
import { api } from "@/lib/api";
import { crNewPath } from "@/module/cr/format";
import { newRepoPath, profilePath } from "@/lib/paths";
import type { NavData } from "../server/nav";
import { Ico } from "./Ico";
import { Mark } from "./Mark";
import { crumbsOf, repoOf } from "./nav";

/**
 * Ends the session on the server, then leaves the app. Only once the server says so: on a shared
 * machine, "signed out" while the session lives on is worse than an error.
 */
async function signOut() {
  const toast = (m: string) => window.LorxApp?.toast(m);
  try {
    const { response } = await api().POST("/api/v1/auth/signout", {});
    // 401: the session had already ended.
    if (response.ok || response.status === 401) {
      location.href = "/";
      return;
    }
    toast(`Couldn't sign you out (HTTP ${response.status}). Try again.`);
  } catch {
    toast("Couldn't reach Lorx to sign you out. Check your connection and try again.");
  }
}

export function toggleSidebar() {
  const root = document.documentElement;
  const collapsed = root.classList.toggle("sb-c");
  try {
    localStorage.setItem("lorx-sidebar", collapsed ? "collapsed" : "open");
  } catch {}
}

export function TopBar({ username, nav }: { username?: string; nav: NavData | null }) {
  const pathname = usePathname();
  const here = repoOf(pathname);
  const known = here && nav?.repos.find((r) => r.owner.toLowerCase() === here.owner.toLowerCase() && r.name.toLowerCase() === here.name.toLowerCase());
  const query = useSearchParams();
  const crumbs = crumbsOf(pathname, username, known?.defaultBranch);
  // A job's log is a page of its own under its run.
  const job = query.get("log") === "1" ? query.get("job") : null;
  if (job && crumbs.length) {
    crumbs[crumbs.length - 1].href = pathname;
    crumbs.push({ text: job });
  }
  return (
    <header className="top" data-od-id="app-bar">
      <a className="skip" href="#main">
        Skip to content
      </a>
      <div className="brand">
        <Link className="home" href={username ? "/dashboard" : "/"} aria-label={username ? "Lorx, home" : "Lorx"}>
          <Mark />
          <span className="wm">Lorx</span>
        </Link>
        {username ? (
          <div className="dd ws-dd">
            <button type="button" className="ws" data-dd="m-ws" aria-expanded="false" aria-haspopup="menu">
              <span>{username}</span> <Ico n="chevD" />
            </button>
            <div className="menu" id="m-ws" hidden>
              <Link href={profilePath(username)}>
                <Ico n="user" />
                Your profile
              </Link>
              <Link href="/dashboard/repositories">
                <Ico n="folder" />
                Repositories
              </Link>
              <Link href="/change-requests">
                <Ico n="cr" />
                Change requests
              </Link>
              <Link href="/settings/account">
                <Ico n="gear" />
                Settings
              </Link>
            </div>
          </div>
        ) : null}
        <span className="cross" />
      </div>
      <div className="bar">
        <button type="button" className="iconbtn collapse" onClick={toggleSidebar} title="Collapse sidebar (Ctrl+\)" aria-label="Collapse sidebar" data-collapse="">
          <Ico n="panel" />
        </button>
        <nav className="crumbs" aria-label="Breadcrumb">
          {crumbs.map((c, i) => (
            <span key={i} className={i === crumbs.length - 1 ? "c last" : "c"}>
              {i ? <span className="sl">/</span> : null}
              {i === crumbs.length - 1 ? <b aria-current="page">{c.text}</b> : c.href ? <Link href={c.href}>{c.text}</Link> : <span>{c.text}</span>}
            </span>
          ))}
        </nav>
        <button type="button" className="search" data-open-pal="" aria-label="Search or run a command">
          <Ico n="search" />
          <span>Search or run a command</span>
          <kbd>⌘K</kbd>
        </button>
        {username ? (
          <>
            <div className="dd new-dd">
              <button type="button" className="btn sm" data-dd="m-new" aria-expanded="false" aria-haspopup="menu">
                <Ico n="plus" />
                New
              </button>
              <div className="menu" id="m-new" hidden>
                <Link href={newRepoPath()}>
                  <Ico n="folder" />
                  <span>
                    Repository<small>Empty, or push what you have</small>
                  </span>
                </Link>
                {here ? (
                  <Link href={crNewPath(here.owner, here.name)}>
                    <Ico n="cr" />
                    <span>
                      Change request<small>In {here.name}</small>
                    </span>
                  </Link>
                ) : null}
                <Link href="/settings/runners#add">
                  <Ico n="runner" />
                  <span>Runner</span>
                </Link>
                <Link href="/settings/account#tokens">
                  <Ico n="key" />
                  <span>Access token</span>
                </Link>
              </div>
            </div>
            <div className="dd">
              <button type="button" className="av" data-dd="m-me" aria-label="Your account" aria-expanded="false" aria-haspopup="menu">
                {(username[0] ?? "?").toUpperCase()}
              </button>
              <div className="menu" id="m-me" hidden>
                <div className="menu-h">Signed in as {username}</div>
                <Link href={profilePath(username)}>
                  <Ico n="user" />
                  Your profile
                </Link>
                <Link href="/settings/account">
                  <Ico n="gear" />
                  Settings
                </Link>
                <Link href="/settings/account#tokens">
                  <Ico n="key" />
                  Tokens and SSH keys
                </Link>
                <button type="button" className="mi" data-open-keys="">
                  <Ico n="term" />
                  Keyboard shortcuts
                </button>
                <div className="sep" />
                <button type="button" className="mi" onClick={() => void signOut()}>
                  <Ico n="logout" />
                  Sign out
                </button>
              </div>
            </div>
          </>
        ) : (
          <Link href={`/sign-in?return=${encodeURIComponent(pathname)}`} className="btn sm">
            Sign in
          </Link>
        )}
        <button type="button" className="iconbtn burger" data-drawer="" aria-label="Menu" aria-controls="side" aria-expanded="false">
          <Ico n="menu" />
        </button>
      </div>
    </header>
  );
}

/** The phone's tab bar. Runs and Changes are the repository's while you are in one. */
export function MobileTabs({ username }: { username?: string }) {
  const pathname = usePathname();
  if (!username) return null;
  const here = repoOf(pathname);
  const root = here ? `/${encodeURIComponent(here.owner)}/${encodeURIComponent(here.name)}` : "";
  const runs = `${root}/actions`;
  const changes = here ? `${root}/crs` : "/change-requests";
  const tabs = [
    ["home", "Home", "/dashboard", pathname === "/dashboard"],
    ["runs", "Runs", runs, pathname.startsWith(runs)],
    ["cr", "Changes", changes, pathname.startsWith(changes) || (!!here && pathname.startsWith(`${root}/cr/`))],
    ["runner", "Runners", "/settings/runners", pathname === "/settings/runners"],
  ] as const;
  return (
    <nav className="mtabs" aria-label="Main">
      {tabs.map(([icon, label, href, on]) => (
        <Link key={label} href={href} className={on ? "on" : undefined} aria-current={on ? "page" : undefined}>
          <Ico n={icon} />
          <span>{label}</span>
        </Link>
      ))}
      <button type="button" data-drawer="" aria-controls="side" aria-expanded="false">
        <Ico n="dots" />
        <span>More</span>
      </button>
    </nav>
  );
}
