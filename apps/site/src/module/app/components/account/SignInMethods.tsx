"use client";

// How this account signs in: its password, and the GitHub identities linked to it
// (/api/v1/user/identities). Unlinking needs step-up, and the server refuses to remove the last
// way in (409 `last_sign_in_method`). Linking goes through GitHub and comes back with ?linked=.

import { Icon } from "@/module/app/components/Icon";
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

const PROVIDER: Record<string, string> = { github: "GitHub" };

export function SignInMethods({ hasPassword, identities, githubSignIn, now: serverNow }: { hasPassword: boolean; identities: Loaded<Identity[]>; githubSignIn: boolean; now: number }) {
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
  const link = async () => {
    let stepUp: string;
    try {
      stepUp = await confirmed();
    } catch (err) {
      if (!(err instanceof StepUpCancelled)) toast("Couldn't confirm it's you. Try again.");
      return;
    }
    location.href = `/api/v1/auth/github/start?intent=link&step_up=${encodeURIComponent(stepUp)}&return_to=${encodeURIComponent("/settings/account#security")}`;
  };

  const github = items.filter((i) => i.provider === "github");

  return (
    <>
      <div className="srow" data-method="password">
        <Icon id="d-lock" />
        <div>
          <p className="st1">Password</p>
          <p className="st2">
            {hasPassword
              ? "Sign in with your username or email and password. It also confirms risky actions. Changing it here is not available yet; use “Forgot password” on the sign-in page."
              : "You have no password: you sign in with GitHub, which also confirms risky actions."}
          </p>
        </div>
        <span className="btns">{hasPassword ? <span className="pill cached">on</span> : <span className="pill">off</span>}</span>
      </div>
      {!identities.ok ? (
        <div className="srow">
          <Icon id="i-github" />
          <div>
            <p className="st1">GitHub</p>
            <p className="st2 bad">
              Couldn&rsquo;t load linked accounts: {identities.message}
              {identities.requestId ? ` (${identities.requestId})` : ""}
            </p>
          </div>
        </div>
      ) : github.length ? (
        github.map((i) => (
          <div className="srow" key={i.id} data-method="github">
            <Icon id="i-github" />
            <div>
              <p className="st1">GitHub · @{i.login}</p>
              <p className="st2">
                {i.email ? `${i.email} · ` : ""}linked {day(i.created_at)}
                {i.last_used_at ? (
                  <>
                    {" · "}
                    <span title={exact(i.last_used_at)}>{`last used ${relative(i.last_used_at, now)}`}</span>
                  </>
                ) : (
                  " · not used to sign in yet"
                )}
              </p>
            </div>
            <span className="btns">
              <span className="pill cached">on</span>
              <button className="btn ghost sm" disabled={busy === i.id} onClick={() => void unlink(i)}>
                Unlink
              </button>
            </span>
          </div>
        ))
      ) : (
        <div className="srow" data-method="github">
          <Icon id="i-github" />
          <div>
            <p className="st1">GitHub</p>
            <p className="st2">{githubSignIn ? "Not linked. Link it to sign in with GitHub." : "This Lorx server does not offer GitHub sign-in."}</p>
          </div>
          <span className="btns">
            {githubSignIn ? (
              <button className="btn ghost sm" onClick={link}>
                Link
              </button>
            ) : null}
          </span>
        </div>
      )}
      {confirmNode}
    </>
  );
}
