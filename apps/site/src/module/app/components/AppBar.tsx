"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { BrandMark } from "@/module/site/components/BrandMark";
import { NAV_BY_ROUTE, route } from "../routes";
import { api } from "@/lib/api";
import { newRepoPath, profilePath } from "@/lib/paths";
import { Icon, ME } from "./Icon";

/**
 * Ends the session on the server, then leaves the app (the link's own target). Only once the
 * server says so: on a shared machine, "signed out" while the session lives on is worse than
 * an error.
 */
/** For a signed-out visitor: sign in, then come back to this page. */
function SignInLink() {
  const here = usePathname();
  return (
    <Link
      href={`/register?return=${encodeURIComponent(here)}#signin`}
      className="btn btn-dark btn-s"
      style={{ marginLeft: "8px" }}
    >
      Sign in
    </Link>
  );
}

async function signOut(e: React.MouseEvent<HTMLAnchorElement>) {
  e.preventDefault();
  const to = e.currentTarget.href;
  try {
    const { response } = await api().POST("/api/v1/auth/signout", {});
    // 401: the session had already ended.
    if (response.ok || response.status === 401) {
      location.href = to;
      return;
    }
    window.LorxApp?.toast(
      `Couldn't sign you out (HTTP ${response.status}). Try again.`,
    );
  } catch {
    window.LorxApp?.toast(
      "Couldn't reach Lorx to sign you out. Check your connection and try again.",
    );
  }
}

const NAV = [
  ["dashboard", "Dashboard", "dashboard.html", "d-home"],
  ["crs", "Change requests", "change-requests.html", "i-cr"],
  ["issues", "Issues", "issues.html", "d-issue"],
  ["projects", "Projects", "projects.html", "i-doc"],
  ["actions", "Actions", "actions.html", "i-actions"],
] as const;

/** Ported from the app bar template in design-source/site/js/app.js; behaviour is in behaviors/app.ts. */
export function AppBar({ username }: { username?: string }) {
  const active = NAV_BY_ROUTE[usePathname()] ?? "";
  return (
    <>
      <a className="skip" href="#main">
        Skip to content
      </a>
      <header className="appbar" data-od-id="app-bar">
        <div className="appbar-row">
          <Link
            href={route("dashboard.html")}
            className="brand"
            aria-label="Lorx dashboard"
          >
            <BrandMark />
            Lorx
          </Link>
          <nav className="app-links" aria-label="Main">
            {NAV.map(([k, t, h, ic]) => (
              <Link
                key={k}
                href={route(h)}
                aria-current={active === k ? "page" : undefined}
              >
                <Icon id={ic} />
                <span>{t}</span>
              </Link>
            ))}
          </nav>
          <button className="cmdk" data-open-pal="">
            <Icon id="i-search" />
            Search or jump to<kbd>⌘K</kbd>
          </button>
          <div className="tools">
            {/* Creating things and notifications are for a signed-in account; a visitor gets Sign in. */}
            {username ? (<>
            <div className="dd">
              <button
                className="btn btn-dark btn-sm new-btn"
                data-dd="m-new"
                aria-expanded="false"
                aria-haspopup="menu"
              >
                <Icon id="d-plus" />
                New
              </button>
              <div className="menu" id="m-new" role="menu" hidden>
                <Link href={newRepoPath()} role="menuitem">
                  <Icon id="i-repo" />
                  <span>
                    Repository<small>Empty, or import with a mirror push</small>
                  </span>
                </Link>
                <Link href={route("issues.html?new")} role="menuitem">
                  <Icon id="d-issue" />
                  <span>Issue</span>
                </Link>
                <Link href={route("compare.html")} role="menuitem">
                  <Icon id="i-cr" />
                  <span>Change request</span>
                </Link>
                <Link href={route("agents.html?new")} role="menuitem">
                  <Icon id="d-bot" />
                  <span>
                    Agent session<small>Scoped workspace and token</small>
                  </span>
                </Link>
                <div className="sep"></div>
                <Link href={route("workflows.html")} role="menuitem">
                  <Icon id="d-template" />
                  <span>Workflow from a template</span>
                </Link>
                <Link
                  href={route("settings-runners.html?register")}
                  role="menuitem"
                >
                  <Icon id="i-runner" />
                  <span>Register a runner</span>
                </Link>
              </div>
            </div>
            <div className="dd">
              <button
                className="icon-btn"
                data-dd="m-notif"
                aria-label="Notifications, 4 unread"
                aria-expanded="false"
              >
                <Icon id="d-bell" />
                <span className="dot"></span>
              </button>
              <div
                className="menu"
                id="m-notif"
                hidden
                style={{ minWidth: "340px" }}
              >
                <div className="menu-h">Notifications</div>
                <Link href={route("change-request.html")}>
                  <Icon id="i-review" />
                  <span>
                    anna requested your review on #42
                    <small>lorx/lorx · 12m</small>
                  </span>
                </Link>
                <Link href={route("run.html?fail")}>
                  <Icon id="d-fail" />
                  <span>
                    ci failed on runner-images<small>test (macos) · 34m</small>
                  </span>
                </Link>
                <Link href={route("change-request.html")}>
                  <Icon id="d-bot" />
                  <span>
                    An agent opened #45 for LX-131
                    <small>needs your approval · 1h</small>
                  </span>
                </Link>
                <Link href={route("issue.html")}>
                  <Icon id="d-issue" />
                  <span>
                    LX-123 moved to In Review<small>from #42</small>
                  </span>
                </Link>
                <div className="sep"></div>
                <div style={{ display: "flex", gap: "4px" }}>
                  <Link
                    href={route("inbox.html")}
                    style={{ justifyContent: "center", flex: "1" }}
                  >
                    Open inbox
                  </Link>
                  <button
                    className="mi"
                    data-mark-read=""
                    style={{
                      justifyContent: "center",
                      color: "var(--muted)",
                      flex: "1",
                    }}
                  >
                    Mark all read
                  </button>
                </div>
              </div>
            </div>
            </>) : null}
            <button
              className="icon-btn theme-btn"
              data-theme-btn=""
              aria-label="Switch theme"
            >
              <svg className="sun" viewBox="0 0 24 24" aria-hidden="true">
                <g
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.7"
                  strokeLinecap="round"
                >
                  <circle cx="12" cy="12" r="4" />
                  <path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4" />
                </g>
              </svg>
              <svg className="moon" viewBox="0 0 24 24" aria-hidden="true">
                <path
                  d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.7"
                  strokeLinejoin="round"
                />
              </svg>
            </button>
            {username ? (
              <div className="dd">
                <button
                  data-dd="m-me"
                  aria-label="Your account"
                  aria-expanded="false"
                  style={{ borderRadius: "50%", marginLeft: "4px" }}
                >
                  <img
                    className="me"
                    src={ME}
                    width="128"
                    height="128"
                    alt=""
                  />
                </button>
                <div className="menu" id="m-me" hidden>
                  <div className="menu-h">
                    {username ? `Signed in as ${username}` : "Signed in"}
                  </div>
                  <Link
                    href={
                      username ? profilePath(username) : route("profile.html")
                    }
                  >
                    <Icon id="i-users" />
                    <span>Your profile</span>
                  </Link>
                  <Link href={route("inbox.html")}>
                    <Icon id="d-bell" />
                    <span>Inbox</span>
                  </Link>
                  <Link href={route("agents.html")}>
                    <Icon id="d-agent" />
                    <span>Agent sessions</span>
                  </Link>
                  <Link href={route("org.html")}>
                    <Icon id="i-repo" />
                    <span>lorx organisation</span>
                  </Link>
                  <Link href={route("settings-account.html#keys")}>
                    <Icon id="i-key" />
                    <span>Tokens and SSH keys</span>
                  </Link>
                  <Link href={route("settings-account.html")}>
                    <Icon id="d-gear" />
                    <span>Settings</span>
                  </Link>
                  <button className="mi" data-open-keys="">
                    <Icon id="d-dots" />
                    <span>Keyboard shortcuts</span>
                  </button>
                  <div className="sep"></div>
                  <a href={route("index.html")} onClick={signOut}>
                    <Icon id="d-logout" />
                    <span>Sign out</span>
                  </a>
                </div>
              </div>
            ) : (
              // Signed out (reading a public repository): sign in, and come back here.
              <SignInLink />
            )}
          </div>
        </div>
      </header>
    </>
  );
}
