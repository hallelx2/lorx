// The /device page (approving `bit auth login`), wired to lorx-server. It draws the design's
// three steps (enter the code, allow this device?, done) with the real request: the client and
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

/** What each capability the server can grant means, in the design's words. */
const CAPABILITY: Record<string, [icon: string, html: string]> = {
  "code:write": ["i-code", "Clone and push to repositories you can write to"],
  "change_requests:write": ["i-cr", "Open and update change requests"],
  review: ["i-cr", "Run <code>bit review</code>"],
  "runs:write": ["i-actions", "Run ci on hosted runners and read job logs"],
  "repos:create": ["i-repo", "Create repositories under your account"],
};
const CANNOT: Record<string, string> = { settings: "settings", secrets: "secrets", access: "who has access" };

/** "a", "a or b", "a, b or c" */
const orList = (items: string[]) => (items.length < 2 ? items.join("") : `${items.slice(0, -1).join(", ")} or ${items[items.length - 1]}`);

export default function init({ setTimeout }: PageTimers) {
  const { $, esc, I, toast } = window.LorxApp;
  const card = $("[data-card]") as HTMLElement;
  const bar = (n: number) =>
    `<div class="steps-i" aria-hidden="true">${[1, 2, 3].map((i) => `<i class="${i <= n ? "on" : ""}"></i>`).join("")}</div>`;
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
    card.innerHTML = `${bar(1)}<h1>Sign in bit on a device</h1><p class="l">Type the code that <code>bit auth login</code> printed in your terminal.</p>
      <form data-cf novalidate><label class="sr-only" for="code">Device code</label><div class="code-in"><input id="code" data-code maxlength="9" autocomplete="one-time-code" autocapitalize="characters" spellcheck="false" placeholder="XXXX-XXXX" value="${esc(val)}" ${err ? 'aria-invalid="true" aria-describedby="code-err"' : ""} /></div>
      ${err ? `<p class="err-t" id="code-err" style="margin-top:10px">${esc(err)}</p>` : ""}
      <div class="acts"><button class="btn btn-dark btn-s">Continue</button></div></form>
      <div class="term3"><span class="d">$</span> bit auth login
<span class="d">! Open ${esc(location.origin)}/device and enter</span> XXXX-XXXX
<span class="d">  Waiting for you to approve…</span></div>`;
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
    const will: string[] = [];
    for (const cap of req.requested_capabilities) {
      if (cap === "ssh_signing_key") continue;
      if (cap === "review" && req.requested_capabilities.includes("change_requests:write")) continue;
      if (cap === "change_requests:write" && req.requested_capabilities.includes("review")) {
        will.push(`<div>${I("i-cr")}<span>Open and update change requests, and run <code>bit review</code></span></div>`);
        continue;
      }
      const [icon, text] = CAPABILITY[cap] ?? ["i-code", esc(cap)];
      will.push(`<div>${I(icon)}<span>${text}</span></div>`);
    }
    const offersKey = req.requested_capabilities.includes("ssh_signing_key") && !!req.ssh_key_fingerprint;
    if (offersKey) {
      will.push(
        `<div>${I("d-key")}<span><label style="display:inline-flex;gap:8px;align-items:baseline;cursor:pointer"><input type="checkbox" data-add-key checked /> Add this machine's SSH key for signing commits <code>${esc(req.ssh_key_fingerprint!)}</code></label></span></div>`,
      );
    }
    const cannot = req.cannot.map((c) => CANNOT[c] ?? c);
    card.innerHTML = `${bar(2)}<h1>Allow this device?</h1><p class="l">bit will act as <b>${esc(me || "you")}</b> from this machine until you sign it out.</p>
      <div class="dev-row"><span class="ic">${I("i-terminal")}</span><div><b>${esc(machine)}</b><small>${esc(where)}${where ? " · " : ""}asked ${esc(ago(req.asked_at))}</small></div></div>
      ${req.same_address_as_you ? "" : `<p class="warn">This request came from a different network than you are on. Only allow it if you just ran <code>bit auth login</code> there yourself.</p>`}
      <div class="will">${will.join("")}</div>
      ${cannot.length ? `<p class="warn">It <b>can't</b> change ${esc(orList(cannot))}.</p>` : ""}
      <div data-stepup hidden><label class="sr-only" for="su-pw">Your password</label><input class="input" id="su-pw" type="password" autocomplete="current-password" placeholder="Confirm with your password" /></div>
      <div class="acts"><button class="btn btn-ghost btn-s" data-deny>Deny</button><button class="btn btn-dark btn-s" data-allow>Allow</button></div>`;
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
          allow.textContent = "Confirm and allow";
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
              ? "Your account signs in with Google. Confirm it's you there, then allow the device."
              : "Your account signs in with GitHub. Confirm it's you there, then allow the device.",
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
    card.innerHTML = `${bar(3)}<div class="big-ic ok">${I("d-okc")}</div><h1>bit is signed in</h1><p class="l">You can close this tab and go back to your terminal.</p>
      <div class="term3"><span class="d">$</span> bit auth login
<span class="ok">Signed in</span> as ${esc(me)} on ${esc(location.host)}${keyAdded ? `\n<span class="ok">Added</span> ${esc(req.client.host || "this machine")}'s key for signing` : ""}
<span class="d">$</span> <span class="d">▍</span></div>
      <div class="acts"><a href="/dashboard" class="btn btn-ghost btn-s">Go to your dashboard</a></div>`;
    toast(`${machine} can now use bit as you.`);
  };
  const denied = () => {
    card.innerHTML = `<div class="big-ic bad">${I("d-fail")}</div><h1>Denied</h1><p class="l">That device wasn't signed in. bit shows an error in the terminal. If you didn't start this, change nothing; the code has already stopped working.</p><div class="acts"><button class="btn btn-ghost btn-s" data-again>Enter another code</button></div>`;
    $("[data-again]")!.addEventListener("click", () => stepCode());
  };
  const expired = () => {
    card.innerHTML = `<div class="big-ic bad">${I("d-clock")}</div><h1>That code has expired</h1><p class="l">Codes last 15 minutes. Run <code>bit auth login</code> again for a new one.</p><div class="acts"><button class="btn btn-ghost btn-s" data-again>Enter a new code</button></div>`;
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
