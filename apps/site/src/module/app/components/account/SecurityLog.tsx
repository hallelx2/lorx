"use client";

// Recent security events on this account (/api/v1/user/security-events): sign-ins, failed
// sign-ins, tokens and keys made or removed, and so on, newest first, with where they came from.
// The first page arrives with the page; older ones load on request.

import { Icon } from "@/module/app/components/Icon";
import { useEffect, useState } from "react";
import type { components } from "@lorx/api";
import { api, LorxApiError, unwrap } from "@/lib/api";
import { exact, relative, useNow } from "./format";

type Event = components["schemas"]["SecurityEvent"];
type Page = { items: Event[]; nextCursor: string | null };
type Loaded<T> = { ok: true; data: T } | { ok: false; message: string; requestId: string };

type Details = Record<string, unknown>;
const str = (v: unknown) => (typeof v === "string" ? v : "");

/** What happened, in words. Unknown actions show as the server names them. */
function describe(e: Event): [text: string, bad?: boolean] {
  const d = (e.details && typeof e.details === "object" ? e.details : {}) as Details;
  const name = str(d.name);
  const repo = str(d.full_name);
  const cr = typeof d.number === "number" ? `#${d.number}` : "";
  const known: Record<string, [string, boolean?]> = {
    "auth.signin": ["Signed in"],
    "auth.signin_failed": ["A sign-in failed", true],
    "auth.signout": ["Signed out"],
    "auth.signup": ["Account created"],
    "auth.email_verified": ["Email address verified"],
    "auth.code_resent": ["Verification code sent again"],
    "auth.verify_failed": ["An email verification code was wrong", true],
    "auth.password_reset_requested": ["Password reset requested"],
    "auth.password_reset": ["Password reset; every session was signed out"],
    "auth.password_reset_failed": ["A password reset link was refused", true],
    "auth.step_up": ["Confirmed it was you"],
    "auth.step_up_failed": ["A confirmation failed: wrong password", true],
    "auth.device_signin": ["A device signed in with bit"],
    "auth.github_start": ["Started signing in with GitHub"],
    "auth.github_new": ["Signed up with GitHub"],
    "auth.github_failed": ["Signing in with GitHub failed", true],
    "auth.google_start": ["Started signing in with Google"],
    "auth.google_new": ["Signed up with Google"],
    "auth.google_failed": ["Signing in with Google failed", true],
    "device.approve": ["Allowed a device to use bit"],
    "device.deny": ["Denied a device"],
    "identity.link": [str(d.provider) === "google" ? (str(d.login) ? `Linked Google (${str(d.login)})` : "Linked Google") : str(d.login) ? `Linked GitHub (@${str(d.login)})` : "Linked a sign-in method"],
    "identity.unlink": ["Unlinked a sign-in method"],
    "oauth.revoke": ["A device was signed out"],
    "oauth.refresh_reused": ["A stolen or replayed device sign-in was blocked", true],
    "token.create": [name ? `Created the token ${name}` : "Created a token"],
    "token.renew": [name ? `Renewed the token ${name}` : "Renewed a token"],
    "token.revoke": [name ? `Revoked the token ${name}` : "Revoked a token"],
    "token.delete": [name ? `Deleted the token ${name}` : "Deleted a token"],
    "ssh_key.add": [name ? `Added the SSH key ${name}` : "Added an SSH key"],
    "ssh_key.update": [name ? `Changed the SSH key ${name}` : "Changed an SSH key"],
    "ssh_key.delete": [name ? `Removed the SSH key ${name}` : "Removed an SSH key"],
    "repo.create": [repo ? `Created ${repo}` : "Created a repository"],
    "repo.delete": [repo ? `Deleted ${repo}` : "Deleted a repository"],
    "repo.restore": [repo ? `Restored ${repo}` : "Restored a repository"],
    "repo.purge": [repo ? `Purged ${repo}` : "Purged a repository"],
    "repo.branch_rule.create": [repo ? `Added a branch rule on ${repo}` : "Added a branch rule"],
    "repo.branch_rule.update": [repo ? `Changed a branch rule on ${repo}` : "Changed a branch rule"],
    "repo.branch_rule.delete": [repo ? `Removed a branch rule on ${repo}` : "Removed a branch rule"],
    "change_request.open": [cr ? `Opened change request ${cr}` : "Opened a change request"],
    "change_request.merge": [cr ? `Merged change request ${cr}` : "Merged a change request"],
    "change_request.resolve": [cr ? `Resolved conflicts on ${cr}` : "Resolved conflicts on a change request"],
    "change_request.revert": [cr ? `Reverted change request ${cr}` : "Reverted a change request"],
  };
  return known[e.action] ?? [e.action];
}

/** "Firefox on Linux"-ish, from a user agent, without a parsing library. */
function client(ua: string | null | undefined): string {
  if (!ua) return "";
  const m = /^(bit|curl|git|Python-urllib|Go-http-client|okhttp)\/([\w.]+)/i.exec(ua);
  if (m) return `${m[1]} ${m[2]}`;
  const browser = /Edg\//.test(ua) ? "Edge" : /Firefox\//.test(ua) ? "Firefox" : /Chrome\//.test(ua) ? "Chrome" : /Safari\//.test(ua) ? "Safari" : "";
  const os = /Android/.test(ua) ? "Android" : /iPhone|iPad/.test(ua) ? "iOS" : /Mac OS X/.test(ua) ? "macOS" : /Windows/.test(ua) ? "Windows" : /Linux/.test(ua) ? "Linux" : "";
  return browser && os ? `${browser} on ${os}` : browser || os || ua.slice(0, 60);
}

export function SecurityLog({ events, now: serverNow }: { events: Loaded<Page>; now: number }) {
  const [page, setPage] = useState<Page>(events.ok ? events.data : { items: [], nextCursor: null });
  useEffect(() => setPage(events.ok ? events.data : { items: [], nextCursor: null }), [events]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const now = useNow(serverNow);

  const more = async () => {
    if (!page.nextCursor) return;
    setLoading(true);
    setError("");
    try {
      const got = unwrap(await api().GET("/api/v1/user/security-events", { params: { query: { limit: 50, cursor: page.nextCursor } } }));
      setPage((p) => ({ items: [...p.items, ...got.items], nextCursor: got.next_cursor ?? null }));
    } catch (err) {
      setError(err instanceof LorxApiError ? err.message : "Couldn't reach Lorx. Try again.");
    } finally {
      setLoading(false);
    }
  };

  if (!events.ok) {
    return (
      <div className="empty">
        <p className="st1"><span>Couldn&rsquo;t load your security log</span></p>
        {events.message}
        {events.requestId ? ` (${events.requestId})` : ""}
      </div>
    );
  }
  if (!page.items.length) {
    return (
      <div className="empty">
        <p className="st1"><span>Nothing yet</span></p>Sign-ins and changes to your tokens and keys show up here.
      </div>
    );
  }
  return (
    <>
      {page.items.map((e) => {
        const [text, bad] = describe(e);
        const from = [client(e.user_agent), e.ip].filter(Boolean).join(" · ");
        return (
          <div className="srow" key={e.id} data-event={e.action}>
            <Icon id={bad ? "d-shield" : e.action.startsWith("token.") ? "d-lock" : e.action.startsWith("ssh_key.") ? "d-key" : "d-clock"} />
            <div>
              <p className="st1"><span className={bad ? "bad-t" : ""}>{text}</span></p>
              <p className="st2">
                <span title={exact(e.occurred_at)}>{relative(e.occurred_at, now)}</span>
                {from ? ` · ${from}` : ""}
                {e.actor === "anonymous" ? " · not signed in" : ""}
              </p>
            </div>
            <code className="when hide-m" title="Request id, for support">{e.request_id}</code>
          </div>
        );
      })}
      {page.nextCursor || error ? (
        <div className="srow">
          <div>{error ? <span className="err-t">{error}</span> : null}</div>
          {page.nextCursor ? (
            <button className="btn ghost sm" disabled={loading} onClick={() => void more()}>
              {loading ? "Loading…" : "Show older"}
            </button>
          ) : null}
        </div>
      ) : null}
    </>
  );
}
