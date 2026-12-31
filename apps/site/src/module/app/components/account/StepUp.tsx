"use client";

// Step-up for the account screen. Risky actions (creating or renewing a token, adding an SSH key,
// letting a key push, unlinking a sign-in method) answer 403 `step_up_required`. `run` then asks
// for the password in a dialog, trades it for a step-up id (POST /auth/step-up), and retries the
// action once with that id in `x-lorx-step-up`. The id lasts a few minutes for this session, so
// it is reused until then instead of asking again. An account with no password confirms with
// GitHub instead, which brings the id back as ?step_up=.

import { Icon } from "@/module/app/components/Icon";
import { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import { api, LorxApiError, unwrap } from "@/lib/api";
import { toast } from "@/module/site/behaviors/site";

export const STEP_UP_HEADER = "x-lorx-step-up";

/** Thrown by `run` when the person closes the password dialog instead of confirming. */
export class StepUpCancelled extends Error {
  constructor() {
    super("Step-up cancelled");
    this.name = "StepUpCancelled";
  }
}

/** Headers for a risky call: the step-up id when there is one. */
export type StepUpHeaders = Record<string, string>;

type Ctx = {
  run: <T>(action: (headers: StepUpHeaders) => Promise<T>) => Promise<T>;
  /**
   * A step-up id for a navigation, which cannot carry the header (linking GitHub): the one in
   * hand if it has time left, else the password dialog's. Rejects with StepUpCancelled.
   */
  confirmed: () => Promise<string>;
};
const StepUpContext = createContext<Ctx | null>(null);

export function useStepUp(): Ctx {
  const ctx = useContext(StepUpContext);
  if (!ctx) throw new Error("useStepUp needs a <StepUpProvider> above it");
  return ctx;
}

/** A step-up the GitHub round trip brought back is good for this long (the server's TTL is 5 minutes). */
const BROUGHT_BACK_MS = 4 * 60_000;

type Pending = { resolve: () => void; reject: (e: unknown) => void; promise: Promise<void> };

export function StepUpProvider({ children, githubSignIn, googleSignIn, identities, hasPassword }: { children: React.ReactNode; githubSignIn: boolean; googleSignIn: boolean; identities: string[]; hasPassword: boolean }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const current = useRef<{ id: string; until: number } | null>(null);
  const pending = useRef<Pending | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  // An account with no password (GitHub only) is offered GitHub straight away.
  const [noPassword, setNoPassword] = useState(!hasPassword);
  useEffect(() => setNoPassword(!hasPassword), [hasPassword]);

  // Back from GitHub with a confirmation: keep it for the next risky action, and out of the address bar.
  useEffect(() => {
    const url = new URL(location.href);
    const brought = url.searchParams.get("step_up");
    if (!brought) return;
    current.current = { id: brought, until: Date.now() + BROUGHT_BACK_MS };
    url.searchParams.delete("step_up");
    history.replaceState(history.state, "", url);
    toast("Confirmed. Go ahead.");
  }, []);

  // One dialog at a time: a second risky action refused while it is open waits on the same
  // answer, and both go ahead (or both stop) with it.
  const ask = useCallback((): Promise<void> => {
    if (pending.current) return pending.current.promise;
    let settle!: Pick<Pending, "resolve" | "reject">;
    const promise = new Promise<void>((resolve, reject) => (settle = { resolve, reject }));
    pending.current = { ...settle, promise };
    setError("");
    setBusy(false);
    if (!dialog.current?.open) dialog.current?.showModal();
    requestAnimationFrame(() => input.current?.focus());
    return promise;
  }, []);

  const fresh = () => {
    const c = current.current;
    return c && c.until > Date.now() + 5_000 ? c.id : null;
  };

  const run = useCallback(
    async <T,>(action: (headers: StepUpHeaders) => Promise<T>): Promise<T> => {
      const headers = (): StepUpHeaders => {
        const id = fresh();
        return id ? { [STEP_UP_HEADER]: id } : {};
      };
      try {
        return await action(headers());
      } catch (e) {
        if (!(e instanceof LorxApiError && e.code === "step_up_required")) throw e;
        // Whatever was sent (nothing, or an id that has since expired) did not do.
        current.current = null;
        await ask();
        return await action(headers());
      }
    },
    [ask],
  );

  const confirmed = useCallback(async (): Promise<string> => {
    const have = fresh();
    if (have) return have;
    await ask();
    const id = fresh();
    if (!id) throw new StepUpCancelled();
    return id;
  }, [ask]);

  const confirm = async (e: React.FormEvent) => {
    e.preventDefault();
    const password = input.current?.value ?? "";
    if (!password) {
      setError("Enter your password.");
      input.current?.focus();
      return;
    }
    setBusy(true);
    setError("");
    try {
      const got = unwrap(await api().POST("/api/v1/auth/step-up", { body: { password } }));
      current.current = { id: got.step_up_id, until: new Date(got.expires_at).getTime() };
      if (input.current) input.current.value = "";
      const p = pending.current;
      pending.current = null;
      dialog.current?.close();
      p?.resolve();
    } catch (err) {
      setBusy(false);
      if (err instanceof LorxApiError && err.code === "no_password") {
        setNoPassword(true);
        return;
      }
      setError(err instanceof LorxApiError ? err.message : "Couldn't reach Lorx. Try again.");
      input.current?.select();
    }
  };

  // Closed by Escape, the X or Cancel: the action does not go ahead.
  const onClose = () => {
    if (input.current) input.current.value = "";
    const p = pending.current;
    pending.current = null;
    p?.reject(new StepUpCancelled());
  };

  const viaProvider = (provider: "github" | "google") => {
    const back = `${location.pathname}${location.search}${location.hash}`;
    location.href = `/api/v1/auth/${provider}/start?intent=step_up&return_to=${encodeURIComponent(back)}`;
  };
  const canGithub = githubSignIn && identities.includes("github");
  const canGoogle = googleSignIn && identities.includes("google");

  return (
    <StepUpContext.Provider value={{ run, confirmed }}>
      {children}
      <dialog className="modal" ref={dialog} onClose={onClose} aria-labelledby="su-t">
        <form onSubmit={confirm} noValidate>
          <div className="modal-h">
            <h2 id="su-t">Confirm it&rsquo;s you</h2>
            <button type="button" className="icon-btn sm" aria-label="Close" onClick={() => dialog.current?.close()}>
              <Icon id="d-x" />
            </button>
          </div>
          <div className="modal-b">
            {noPassword ? (
              <p style={{ fontSize: 14, color: "var(--ink-2)" }}>
                {canGithub || canGoogle
                  ? "Your account has no password. Confirm it's you with a linked sign-in; you'll come back here to finish."
                  : "Your account has no password to confirm with, and this server does not offer a linked sign-in you can use."}
              </p>
            ) : (
              <>
                <p style={{ fontSize: 14, color: "var(--ink-2)" }}>This changes how your account can be reached. Enter your password to go ahead.</p>
                <div className="field">
                  <label htmlFor="su-pw">Password</label>
                  <input
                    id="su-pw"
                    ref={input}
                    className="inp"
                    type="password"
                    autoComplete="current-password"
                    aria-invalid={error ? true : undefined}
                    aria-describedby={error ? "su-err" : undefined}
                  />
                  {error ? (
                    <span className="err-t" id="su-err">
                      {error}
                    </span>
                  ) : null}
                </div>
              </>
            )}
          </div>
          <div className="modal-f">
            <button type="button" className="btn btn-ghost btn-s" onClick={() => dialog.current?.close()}>
              Cancel
            </button>
            {noPassword ? (
              <>
                {canGithub ? (
                  <button type="button" className="btn btn-dark btn-s" onClick={() => viaProvider("github")}>
                    Confirm with GitHub
                  </button>
                ) : null}
                {canGoogle ? (
                  <button type="button" className="btn btn-dark btn-s" onClick={() => viaProvider("google")}>
                    Confirm with Google
                  </button>
                ) : null}
              </>
            ) : (
              <button className="btn btn-dark btn-s" disabled={busy}>
                {busy ? "Checking…" : "Confirm"}
              </button>
            )}
          </div>
        </form>
      </dialog>
    </StepUpContext.Provider>
  );
}
