"use client";
// Every change the CR screens make goes through `send`: the browser's API client (same-origin
// proxy, CSRF handled in @/lib/api), with step-up handled in one place. When the server answers
// `step_up_required`, the person is asked for their password (the StepUpDialog mounted on the
// page), the confirmation is fetched, and the call is sent again with it.
import { api, LorxApiError, unwrap } from "@/lib/api";

type Res<T> = { data?: T; error?: unknown; response: Response };
export type Headers = Record<string, string>;

type Ask = (wrongPassword: boolean) => Promise<string | null>;
let ask: Ask | null = null;

/** The mounted StepUpDialog registers how to ask for a password; null when none is mounted. */
export function registerStepUp(fn: Ask | null) {
  ask = fn;
}

/** Sends a call; on `step_up_required` asks for the password and sends it once more with the confirmation. */
export async function send<T>(call: (headers: Headers) => Promise<Res<T>>): Promise<T> {
  try {
    return unwrap(await call({}));
  } catch (err) {
    if (!(err instanceof LorxApiError) || err.code !== "step_up_required" || !ask) throw err;
    for (let attempt = 0; ; attempt++) {
      const password = await ask(attempt > 0);
      if (password === null) throw new LorxApiError(403, "step_up_cancelled", "Cancelled: nothing was changed.", err.requestId);
      try {
        const { step_up_id } = unwrap(await api().POST("/api/v1/auth/step-up", { body: { password } }));
        return unwrap(await call({ "x-lorx-step-up": step_up_id }));
      } catch (again) {
        // A wrong password asks again; anything else is the caller's to show.
        if (again instanceof LorxApiError && (again.code === "invalid_credentials" || again.status === 401)) continue;
        throw again;
      }
    }
  }
}

/** The error's message in plain words, with the server's request id to quote when it is ours. */
export function messageOf(err: unknown): string {
  if (err instanceof LorxApiError) {
    const fields = Object.values(err.fields ?? {}).filter(Boolean);
    const detail = err.code === "validation_failed" && fields.length ? `${err.message} ${fields.join(" ")}` : err.message;
    return err.status >= 500 && err.requestId ? `${detail} (reference ${err.requestId})` : detail;
  }
  return "Lorx isn’t answering. Check your connection and try again.";
}


export { api, LorxApiError };
