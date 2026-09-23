// The /device page (approving `bit auth login`), wired to lorx-server. It draws the design's
// three steps (enter the code, allow this device?, done) with the real request: the client and
// machine the device reported, where it asked from, and the SSH key it offers for signing.
// ?code= pre-fills the code, as the link bit prints does.

import { api, LorxApiError, unwrap } from "@/lib/api";
import type { PageTimers } from "@/lib/wire-page";

type Request = {
  user_code: string;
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

export default function init({ setTimeout }: PageTimers) {
  const { $, esc, I, toast } = window.LorxApp;
  const card = $("[data-card]") as HTMLElement;
  const bar = (n: number) =>
    `<div class="steps-i" aria-hidden="true">${[1, 2, 3].map((i) => `<i class="${i <= n ? "on" : ""}"></i>`).join("")}</div>`;
  let me = "";
  api()
    .GET("/api/v1/me", {})
    .then((r) => (me = r.data?.username ?? ""));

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

  const stepConfirm = (req: Request) => {
    const who = [req.client.name, req.client.version].filter(Boolean).join(" ");
    const machine = req.client.host ? `${who} on ${req.client.host}` : who;
    const where = [req.client.os, req.client.arch, req.ip].filter(Boolean).join(" · ");
    card.innerHTML = `${bar(2)}<h1>Allow this device?</h1><p class="l">bit will act as <b>${esc(me || "you")}</b> from this machine until you sign it out.</p>
      <div class="dev-row"><span class="ic">${I("i-terminal")}</span><div><b>${esc(machine)}</b><small>${esc(where)}${where ? " · " : ""}asked ${esc(ago(req.asked_at))}</small></div></div>
      ${req.same_address_as_you ? "" : `<p class="warn">This request came from a different network than you are on. Only allow it if you just ran <code>bit auth login</code> there yourself.</p>`}
      <div class="will"><div>${I("i-code")}<span>Clone and push to repositories you can write to</span></div><div>${I("i-cr")}<span>Open and update change requests, and run <code>bit review</code></span></div><div>${I("i-actions")}<span>Run ci on hosted runners and read job logs</span></div>${req.ssh_key_fingerprint ? `<div>${I("d-key")}<span>Add this machine's SSH key for signing commits <code>${esc(req.ssh_key_fingerprint)}</code></span></div>` : ""}</div>
      <p class="warn">It <b>can't</b> change settings, secrets or who has access.</p>
      <div data-stepup hidden><label class="sr-only" for="su-pw">Your password</label><input class="input" id="su-pw" type="password" autocomplete="current-password" placeholder="Confirm with your password" /></div>
      <div class="acts"><button class="btn btn-ghost btn-s" data-deny>Deny</button><button class="btn btn-dark btn-s" data-allow>Allow</button></div>`;
    const allow = $("[data-allow]") as HTMLButtonElement;
    const stepUpBox = $("[data-stepup]") as HTMLElement;
    let stepUpId: string | undefined;
    allow.addEventListener("click", async () => {
      allow.disabled = true;
      try {
        if (!stepUpBox.hidden && !stepUpId) {
          const password = ($("#su-pw") as HTMLInputElement).value;
          stepUpId = unwrap(await api().POST("/api/v1/auth/step-up", { body: { password } })).step_up_id;
        }
        unwrap(
          await api().POST("/api/v1/device/{user_code}/approve", {
            params: { path: { user_code: req.user_code }, header: stepUpId ? { "x-lorx-step-up": stepUpId } : undefined },
            body: { add_ssh_key: true },
          } as never),
        );
        done(machine, req);
      } catch (err) {
        allow.disabled = false;
        if (err instanceof LorxApiError && err.code === "step_up_required") {
          stepUpBox.hidden = false;
          allow.textContent = "Confirm and allow";
          ($("#su-pw") as HTMLInputElement).focus();
          return;
        }
        if (err instanceof LorxApiError && err.status === 410) return expired();
        stepUpId = undefined;
        toast(err instanceof LorxApiError ? err.message : "Something went wrong. Try again.");
      }
    });
    $("[data-deny]")!.addEventListener("click", async () => {
      try {
        unwrap(await api().POST("/api/v1/device/{user_code}/deny", { params: { path: { user_code: req.user_code } } }));
      } catch {
        // A code that is no longer waiting has stopped working anyway.
      }
      denied();
    });
  };

  const done = (machine: string, req: Request) => {
    card.innerHTML = `${bar(3)}<div class="big-ic ok">${I("d-okc")}</div><h1>bit is signed in</h1><p class="l">You can close this tab and go back to your terminal.</p>
      <div class="term3"><span class="d">$</span> bit auth login
<span class="ok">Signed in</span> as ${esc(me)} on ${esc(location.host)}${req.ssh_key_fingerprint ? `\n<span class="ok">Added</span> ${esc(req.client.host || "this machine")}'s key for signing` : ""}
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

  const pre = new URLSearchParams(location.search).get("code");
  setTimeout(() => (pre ? stepCode(pre.toUpperCase()) : stepCode()), 0);
}
