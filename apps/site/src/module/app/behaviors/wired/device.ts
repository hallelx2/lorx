// The /device page (approving `bit auth login`), wired to lorx-server. It draws the
// three steps (enter the code, approve this device?, done) with the real request: the client and
// machine the device reported, where it asked from, what it will be allowed to do (as the
// server states it), and the SSH key it offers for signing.
// ?code= pre-fills the code, as the link bit prints does. ?step_up= is the confirmation a
// GitHub-only account brings back from GitHub (it has no password to type here).

import { api, LorxApiError, unwrap } from "@/lib/api";
import type { PageTimers } from "@/lib/wire-page";

type Request = {
  user_code: string;
  requested_capabilities: string[];
  cannot: string[];
  client: { id: string; name: string; version: string; host: string; os: string; arch: string };
  asked_at: string;
  ip?: string | null;
  same_address_as_you: boolean;
  ssh_key_fingerprint?: string | null;
};

function ago(iso: string): string {
  const s = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 1000));
  if (s < 60) return `${s} second${s === 1 ? "" : "s"} ago`;
  const m = Math.round(s / 60);
  return `${m} minute${m === 1 ? "" : "s"} ago`;
}

/** What each capability the server can grant means, in a few words. */
const CAPABILITY: Record<string, string> = {
  "code:write": "repositories you can write to",
  "change_requests:write": "change requests",
  review: "reviews",
  "runs:write": "runs and their logs",
  "repos:create": "creating repositories",
};
const CANNOT: Record<string, string> = { settings: "settings", secrets: "secrets", access: "who has access" };

/** "a", "a or b", "a, b or c" */
const orList = (items: string[]) => (items.length < 2 ? items.join("") : `${items.slice(0, -1).join(", ")} or ${items[items.length - 1]}`);

export default function init({ setTimeout }: PageTimers) {
  const { $, toast } = window.LorxApp;
  const esc = (t: string) => t.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
  const card = $("[data-card]") as HTMLElement;
  const MARK = document.querySelector(".brand svg")?.outerHTML ?? "";
  const top = `<div class="dev-top">${MARK}<b>Lorx</b></div>`;
  /** The code in the design's boxes. */
  const boxes = (code: string) => `<div class="dcode" role="img" aria-label="${esc(code)}">${[...code].map((c) => (c === "-" ? "<i>–</i>" : `<span>${esc(c)}</span>`)).join("")}</div>`;
  let me = "";
  let identities: string[] = [];
  const meReady = api()
    .GET("/api/v1/me", {})
    .then((r) => {
      me = r.data?.username ?? "";
      identities = r.data?.identities ?? [];
    })
    .catch(() => undefined);

  const stepCode = (val = "", err = "") => {
    card.innerHTML = `${top}<h1>Sign in bit on a device</h1><p class="sub">Type the code that <code>bit auth login</code> printed in your terminal.</p>
      <form data-cf novalidate><label class="sr-only" for="code">Device code</label><input class="inp mono dev-in" id="code" data-code maxlength="9" autocomplete="one-time-code" autocapitalize="characters" spellcheck="false" placeholder="XXXX-XXXX" value="${esc(val)}" ${err ? 'aria-invalid="true" aria-describedby="code-err"' : ""} />
      ${err ? `<p class="err-t" id="code-err" role="alert">${esc(err)}</p>` : ""}
      <div class="dev-acts"><button class="btn pri">Continue</button></div></form>`;
    const inp = $("[data-code]") as HTMLInputElement;
    inp.focus();
    inp.addEventListener("input", () => {
      let v = inp.value.toUpperCase().replace(/[^A-Z0-9]/g, "").slice(0, 8);
      if (v.length > 4) v = `${v.slice(0, 4)}-${v.slice(4)}`;
      inp.value = v;
    });
    $("[data-cf]")!.addEventListener("submit", async (e: Event) => {
      e.preventDefault();
      const v = inp.value.trim();
      if (v.replace("-", "").length < 8) return stepCode(v, "The code has 8 letters.");
      try {
        const req = unwrap(await api().GET("/api/v1/device/{user_code}", { params: { path: { user_code: v } } })) as Request;
        stepConfirm(req);
      } catch (err) {
        if (err instanceof LorxApiError && err.status === 410) return expired();
        if (err instanceof LorxApiError && err.status === 404) {
          return stepCode(v, "That code doesn’t match a waiting device. Check the terminal and try again.");
        }
        stepCode(v, err instanceof LorxApiError ? err.message : "Something went wrong. Try again.");
      }
    });
  };

  const stepConfirm = (req: Request, broughtStepUp?: string) => {
    const who = [req.client.name, req.client.version].filter(Boolean).join(" ");
    const machine = req.client.host ? `${who} on ${req.client.host}` : who;
    const where = [req.client.os, req.client.arch, req.ip].filter(Boolean).join(" · ");
    const access = req.requested_capabilities.filter((c) => c !== "ssh_signing_key").map((c) => CAPABILITY[c] ?? c);
    const offersKey = req.requested_capabilities.includes("ssh_signing_key") && !!req.ssh_key_fingerprint;
    const cannot = req.cannot.map((c) => CANNOT[c] ?? c);
    card.innerHTML = `${top}<h1>Approve bit on this device?</h1><p class="sub">Check that this code matches the one in your terminal. bit will act as <b>${esc(me || "you")}</b> until you sign it out.</p>
      ${boxes(req.user_code)}
      <dl class="kv"><dt>Device</dt><dd>${esc(machine)}</dd>${where ? `<dt>From</dt><dd>${esc(where)}</dd>` : ""}<dt>Access</dt><dd>${esc(access.join(", "))}</dd>${
        cannot.length ? `<dt>Can't change</dt><dd>${esc(orList(cannot))}</dd>` : ""
      }<dt>Requested</dt><dd>${esc(ago(req.asked_at))}</dd></dl>
      ${req.same_address_as_you ? "" : `<p class="note">This request came from a different network than you are on. Only approve it if you just ran bit auth login there yourself.</p>`}
      ${offersKey ? `<label class="check dev-key"><input type="checkbox" data-add-key checked /><span>Add this machine's SSH key for signing commits<small class="mono">${esc(req.ssh_key_fingerprint!)}</small></span></label>` : ""}
      <div data-stepup hidden><label class="sr-only" for="su-pw">Your password</label><input class="inp" id="su-pw" type="password" autocomplete="current-password" placeholder="Confirm with your password" /></div>
      <div class="dev-acts"><button class="btn ghost" data-deny>Deny</button><button class="btn pri" data-allow>Approve</button></div>`;
    const allow = $("[data-allow]") as HTMLButtonElement;
    const stepUpBox = $("[data-stepup]") as HTMLElement;
    let stepUpId: string | undefined = broughtStepUp;
    let viaGithub = false;
    let stepUpProvider: "github" | "google" = "github";
    // A passwordless account confirms with a linked provider, which sends it back here with ?step_up=.
    const confirmWithGithub = () => {
      const back = `/device?code=${encodeURIComponent(req.user_code)}`;
      location.href = `/api/v1/auth/${stepUpProvider}/start?intent=step_up&return_to=${encodeURIComponent(back)}`;
    };
    const approve = async () => {
      allow.disabled = true;
      try {
        if (!stepUpBox.hidden && !stepUpId) {
          const password = ($("#su-pw") as HTMLInputElement).value;
          stepUpId = unwrap(await api().POST("/api/v1/auth/step-up", { body: { password } })).step_up_id;
        }
        const addKey = offersKey && ($("[data-add-key]") as HTMLInputElement | null)?.checked !== false;
        unwrap(
          await api().POST("/api/v1/device/{user_code}/approve", {
            params: { path: { user_code: req.user_code } },
            headers: stepUpId ? { "x-lorx-step-up": stepUpId } : undefined,
            body: { add_ssh_key: addKey },
          }),
        );
        await meReady;
        done(machine, req, addKey);
      } catch (err) {
        allow.disabled = false;
        if (err instanceof LorxApiError && err.code === "step_up_required") {
          // Whatever confirmation was sent (none, or one that has expired) did not do.
          stepUpId = undefined;
          stepUpBox.hidden = false;
          allow.textContent = "Confirm and approve";
          ($("#su-pw") as HTMLInputElement).focus();
          return;
        }
        if (err instanceof LorxApiError && err.code === "no_password") {
          stepUpId = undefined;
          stepUpBox.hidden = true;
          await meReady;
          const providers = (await fetch("/api/v1/auth/providers", { credentials: "include" }).then((r) => (r.ok ? r.json() : {})).catch(() => ({}))) as { github?: boolean; google?: boolean };
          const canGoogle = Boolean(providers.google) && identities.includes("google");
          const canGithub = Boolean(providers.github) && identities.includes("github");
          stepUpProvider = canGoogle && !canGithub ? "google" : "github";
          allow.textContent = stepUpProvider === "google" ? "Confirm with Google" : "Confirm with GitHub";
          viaGithub = true;
          toast(
            stepUpProvider === "google"
              ? "Your account signs in with Google. Confirm it's you there, then approve the device."
              : "Your account signs in with GitHub. Confirm it's you there, then approve the device.",
          );
          return;
        }
        if (err instanceof LorxApiError && err.status === 410) return expired();
        stepUpId = undefined;
        toast(err instanceof LorxApiError ? err.message : "Something went wrong. Try again.");
      }
    };
    allow.addEventListener("click", () => (viaGithub ? confirmWithGithub() : void approve()));
    $("[data-deny]")!.addEventListener("click", async () => {
      const deny = $("[data-deny]") as HTMLButtonElement;
      deny.disabled = true;
      try {
        unwrap(await api().POST("/api/v1/device/{user_code}/deny", { params: { path: { user_code: req.user_code } } }));
      } catch (err) {
        // 404 and 410: the code is no longer waiting, so it has stopped working anyway.
        if (!(err instanceof LorxApiError && (err.status === 404 || err.status === 410))) {
          deny.disabled = false;
          toast(`Couldn't deny it: ${err instanceof LorxApiError ? err.message : "Lorx isn't answering"}. The code still works until it expires, so try again.`);
          return;
        }
      }
      denied();
    });
    // Back from GitHub with a confirmation: finish what the person started.
    if (broughtStepUp) void approve();
  };

  const done = (machine: string, req: Request, keyAdded: boolean) => {
    card.innerHTML = `${top}<h1>bit is signed in</h1><p class="sub">${esc(machine)} can now use bit as ${esc(me || "you")}.${keyAdded ? ` ${esc(req.client.host || "This machine")}'s key was added for signing.` : ""} You can close this tab and go back to your terminal.</p>
      <div class="dev-acts"><a href="/dashboard" class="btn ghost">Go to your dashboard</a></div>`;
    toast(`${machine} can now use bit as you.`);
  };
  const denied = () => {
    card.innerHTML = `${top}<h1>Denied</h1><p class="sub">That device wasn't signed in. bit shows an error in the terminal. If you didn't start this, change nothing; the code has already stopped working.</p><div class="dev-acts"><button class="btn ghost" data-again>Enter another code</button></div>`;
    $("[data-again]")!.addEventListener("click", () => stepCode());
  };
  const expired = () => {
    card.innerHTML = `${top}<h1>That code has expired</h1><p class="sub">Codes last 15 minutes. Run <code>bit auth login</code> again for a new one.</p><div class="dev-acts"><button class="btn ghost" data-again>Enter a new code</button></div>`;
    $("[data-again]")!.addEventListener("click", () => stepCode());
  };

  const params = new URLSearchParams(location.search);
  const pre = params.get("code")?.toUpperCase();
  const broughtStepUp = params.get("step_up") ?? undefined;
  if (broughtStepUp) {
    // Single use: keep it out of the address bar and history.
    const clean = new URL(location.href);
    clean.searchParams.delete("step_up");
    history.replaceState(history.state, "", clean);
  }
  setTimeout(async () => {
    if (!pre || !broughtStepUp) return pre ? stepCode(pre) : stepCode();
    try {
      stepConfirm(unwrap(await api().GET("/api/v1/device/{user_code}", { params: { path: { user_code: pre } } })) as Request, broughtStepUp);
    } catch (err) {
      if (err instanceof LorxApiError && err.status === 410) return expired();
      stepCode(pre, "That code doesn’t match a waiting device. Check the terminal and try again.");
    }
  }, 0);
}
