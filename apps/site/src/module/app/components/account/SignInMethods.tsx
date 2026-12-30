"use client";

// How this account signs in: its password, and the GitHub identities linked to it
// (/api/v1/user/identities). Unlinking needs step-up, and the server refuses to remove the last
// way in (409 `last_sign_in_method`). Linking goes through GitHub and comes back with ?linked=.

import { useEffect, useState } from "react";
import { useRouter } from "next/navigation";
import type { components } from "@lorx/api";
import { api, LorxApiError, unwrap } from "@/lib/api";
import { toast } from "@/module/site/behaviors/site";
import { day, exact, relative, useNow } from "./format";
import { StepUpCancelled, useStepUp } from "./StepUp";
import { useConfirm } from "./Confirm";

type Identity = components["schemas"]["IdentityOut"];
type Loaded<T> = { ok: true; data: T } | { ok: false; message: string; requestId: string };

const PROVIDER: Record<string, string> = { github: "GitHub", google: "Google" };

export function SignInMethods({ hasPassword, identities, githubSignIn, googleSignIn, now: serverNow }: { hasPassword: boolean; identities: Loaded<Identity[]>; githubSignIn: boolean; googleSignIn: boolean; now: number }) {
  const router = useRouter();
  const { run, confirmed } = useStepUp();
  const [confirmNode, confirm] = useConfirm();
  const [items, setItems] = useState<Identity[]>(identities.ok ? identities.data : []);
  useEffect(() => setItems(identities.ok ? identities.data : []), [identities]);
  const [busy, setBusy] = useState<string | null>(null);
  const now = useNow(serverNow);

  // Back from linking on GitHub.
  useEffect(() => {
    const url = new URL(location.href);
    const linked = url.searchParams.get("linked");
    if (!linked) return;
    url.searchParams.delete("linked");
    history.replaceState(history.state, "", url);
    toast(`${PROVIDER[linked] ?? linked} is linked. You can sign in with it now.`);
  }, []);

  const unlink = async (i: Identity) => {
    const name = PROVIDER[i.provider] ?? i.provider;
    const yes = await confirm({
      title: `Unlink ${name}?`,
      body: `You won't be able to sign in with ${name} as @${i.login} any more. You can link it again later.`,
      yes: `Unlink ${name}`,
    });
    if (!yes) return;
    setBusy(i.id);
    try {
      await run(async (headers) => unwrap(await api().DELETE("/api/v1/user/identities/{id}", { params: { path: { id: i.id } }, headers })));
      setItems((xs) => xs.filter((x) => x.id !== i.id));
      toast(`Unlinked ${name}.`);
      router.refresh();
    } catch (err) {
      if (!(err instanceof StepUpCancelled)) toast(err instanceof LorxApiError ? err.message : "Couldn't reach Lorx. Try again.");
    } finally {
      setBusy(null);
    }
  };

  // Linking adds a lasting way into the account, so it needs step-up; a navigation cannot send
  // the header, so the id goes in the query.
  const link = async (provider: "github" | "google") => {
    let stepUp: string;
    try {
      stepUp = await confirmed();
    } catch (err) {
      if (!(err instanceof StepUpCancelled)) toast("Couldn't confirm it's you. Try again.");
      return;
    }
    location.href = `/api/v1/auth/${provider}/start?intent=link&step_up=${encodeURIComponent(stepUp)}&return_to=${encodeURIComponent("/settings/account#security")}`;
  };

  const github = items.filter((i) => i.provider === "github");
  const google = items.filter((i) => i.provider === "google");

  return (
    <>
      <div className="sec-card" data-method="password">
        <span className="ic">
          <svg aria-hidden="true">
            <use href="#d-lock" />
          </svg>
        </span>
        <div>
          <b>Password</b>
          <small>
            {hasPassword
              ? "Sign in with your username or email and password. It also confirms risky actions. Changing it here is not available yet; use “Forgot password” on the sign-in page."
              : "You have no password: you sign in with a linked account, which also confirms risky actions."}
          </small>
        </div>
        <div>{hasPassword ? <span className="on-t">On</span> : <span className="muted" style={{ fontSize: 12.5 }}>Off</span>}</div>
      </div>
      {!identities.ok ? (
        <div className="sec-card">
          <span className="ic">
            <svg aria-hidden="true">
              <use href="#i-github" />
            </svg>
          </span>
          <div>
            <b>GitHub</b>
            <small className="bad-t">
              Couldn&rsquo;t load linked accounts: {identities.message}
              {identities.requestId ? ` (${identities.requestId})` : ""}
            </small>
          </div>
          <div />
        </div>
      ) : github.length ? (
        github.map((i) => (
          <div className="sec-card" key={i.id} data-method="github">
            <span className="ic">
              <svg aria-hidden="true">
                <use href="#i-github" />
              </svg>
            </span>
            <div>
              <b>GitHub · @{i.login}</b>
              <small>
                {i.email ? `${i.email} · ` : ""}linked {day(i.created_at)}
                {i.last_used_at ? (
                  <>
                    {" · "}
                    <span title={exact(i.last_used_at)}>{`last used ${relative(i.last_used_at, now)}`}</span>
                  </>
                ) : (
                  " · not used to sign in yet"
                )}
              </small>
            </div>
            <div>
              <span className="on-t">On</span>
              <button className="btn btn-ghost btn-xs" disabled={busy === i.id} onClick={() => void unlink(i)}>
                Unlink
              </button>
            </div>
          </div>
        ))
      ) : (
        <div className="sec-card" data-method="github">
          <span className="ic">
            <svg aria-hidden="true">
              <use href="#i-github" />
            </svg>
          </span>
          <div>
            <b>GitHub</b>
            <small>{githubSignIn ? "Not linked. Link it to sign in with GitHub." : "This Lorx server does not offer GitHub sign-in."}</small>
          </div>
          <div>
            {githubSignIn ? (
              <button className="btn btn-ghost btn-xs" onClick={() => void link("github")}>
                Link
              </button>
            ) : null}
          </div>
        </div>
      )}
      {!identities.ok ? null : google.length ? (
        google.map((i) => (
          <div className="sec-card" key={i.id} data-method="google">
            <span className="ic">
              <svg aria-hidden="true" viewBox="0 0 24 24">
                <path fill="currentColor" d="M21.6 12.23c0-.74-.07-1.45-.19-2.13H12v4.03h5.38a4.6 4.6 0 0 1-2 3.02v2.5h3.23c1.89-1.74 2.99-4.3 2.99-7.42Z" />
                <path fill="currentColor" d="M12 22c2.7 0 4.96-.9 6.62-2.35l-3.23-2.5c-.9.6-2.04.96-3.39.96-2.6 0-4.81-1.76-5.6-4.12H3.07v2.58A10 10 0 0 0 12 22Z" />
                <path fill="currentColor" d="M6.4 13.99A6 6 0 0 1 6.08 12c0-.69.12-1.36.32-1.99V7.43H3.07A10 10 0 0 0 2 12c0 1.61.39 3.14 1.07 4.57l3.33-2.58Z" />
                <path fill="currentColor" d="M12 5.96c1.47 0 2.79.5 3.83 1.5l2.87-2.87C16.95 2.97 14.7 2 12 2A10 10 0 0 0 3.07 7.43l3.33 2.58C7.19 7.72 9.4 5.96 12 5.96Z" />
              </svg>
            </span>
            <div>
              <b>Google · {i.login}</b>
              <small>
                {i.email ? `${i.email} · ` : ""}linked {day(i.created_at)}
                {i.last_used_at ? (
                  <>
                    {" · "}
                    <span title={exact(i.last_used_at)}>{`last used ${relative(i.last_used_at, now)}`}</span>
                  </>
                ) : (
                  " · not used to sign in yet"
                )}
              </small>
            </div>
            <div>
              <span className="on-t">On</span>
              <button className="btn btn-ghost btn-xs" disabled={busy === i.id} onClick={() => void unlink(i)}>
                Unlink
              </button>
            </div>
          </div>
        ))
      ) : (
        <div className="sec-card" data-method="google">
          <span className="ic">
            <svg aria-hidden="true" viewBox="0 0 24 24">
              <path fill="currentColor" d="M21.6 12.23c0-.74-.07-1.45-.19-2.13H12v4.03h5.38a4.6 4.6 0 0 1-2 3.02v2.5h3.23c1.89-1.74 2.99-4.3 2.99-7.42Z" />
              <path fill="currentColor" d="M12 22c2.7 0 4.96-.9 6.62-2.35l-3.23-2.5c-.9.6-2.04.96-3.39.96-2.6 0-4.81-1.76-5.6-4.12H3.07v2.58A10 10 0 0 0 12 22Z" />
              <path fill="currentColor" d="M6.4 13.99A6 6 0 0 1 6.08 12c0-.69.12-1.36.32-1.99V7.43H3.07A10 10 0 0 0 2 12c0 1.61.39 3.14 1.07 4.57l3.33-2.58Z" />
              <path fill="currentColor" d="M12 5.96c1.47 0 2.79.5 3.83 1.5l2.87-2.87C16.95 2.97 14.7 2 12 2A10 10 0 0 0 3.07 7.43l3.33 2.58C7.19 7.72 9.4 5.96 12 5.96Z" />
            </svg>
          </span>
          <div>
            <b>Google</b>
            <small>{googleSignIn ? "Not linked. Link it to sign in with Google." : "This Lorx server does not offer Google sign-in."}</small>
          </div>
          <div>
            {googleSignIn ? (
              <button className="btn btn-ghost btn-xs" onClick={() => void link("google")}>
                Link
              </button>
            ) : null}
          </div>
        </div>
      )}
      {confirmNode}
    </>
  );
}
