// Auth screens wired to lorx-server. Sample names and codes in the design are placeholders.
// Where the mockup and the server disagree, the server wins:
// - sign-in accepts a username or an email;
// - Pro starts the account on Free and joins the Pro waitlist;
// - the username confirmation step does not ask for terms again, because the complete call does not take them.
//
// Deep links: #signin, ?plan=, ?type=, ?return=, ?error=,
// ?github_token= / ?google_token= (choose a username), and #reset=<token>.

import { api, LorxApiError, unwrap } from "@/lib/api";
import type { PageTimers } from "@/lib/wire-page";
import { toast, validate } from "../site";

type Providers = { github?: boolean; google?: boolean };

const AUTH_ERRORS: Record<string, string> = {
  github_state: "That GitHub sign-in expired or was already used. Try again.",
  github_denied: "GitHub sign-in was cancelled.",
  github_email_exists:
    "Your GitHub email already has a Lorx account. Sign in with your password, then link GitHub in account settings.",
  github_no_verified_email: "Verify your email address on GitHub first, then try again.",
  github_failed: "GitHub sign-in failed. Try again.",
  github_unreachable: "Couldn't reach GitHub. Try again in a moment.",
  google_state: "That Google sign-in expired or was already used. Try again.",
  google_denied: "Google sign-in was cancelled.",
  google_email_exists:
    "Your Google email already has a Lorx account. Sign in with your password, then link Google in account settings.",
  google_no_verified_email: "Verify your email address on Google first, then try again.",
  google_failed: "Google sign-in failed. Try again.",
  google_unreachable: "Couldn't reach Google. Try again in a moment.",
  account_disabled: "That account is disabled.",
  signup_closed: "This server creates accounts by invitation only.",
  reset_expired: "That reset link has expired or was already used. Request a new one.",
};

function returnPath(params: URLSearchParams): string {
  const r = params.get("return") ?? "";
  if (!r.startsWith("/")) return "/dashboard";
  try {
    const u = new URL(r, location.origin);
    if (u.origin === location.origin && !u.pathname.startsWith("//"))
      return `${u.pathname}${u.search}${u.hash}`;
  } catch {
    // not a URL
  }
  return "/dashboard";
}

function message(e: unknown): string {
  if (e instanceof LorxApiError) {
    return e.code === "rate_limited" ? "Too many attempts. Wait a moment and try again." : e.message;
  }
  return "Something went wrong. Check your connection and try again.";
}

function fieldError(input: HTMLInputElement | null, text: string) {
  if (!input) {
    toast(text);
    return;
  }
  input.setCustomValidity(text);
  input.reportValidity();
  input.closest(".field-wrap")?.classList.add("invalid");
  const err = input.closest(".field-wrap")?.querySelector(".err");
  if (err) err.textContent = text;
  input.addEventListener(
    "input",
    () => {
      input.setCustomValidity("");
      input.closest(".field-wrap")?.classList.remove("invalid");
    },
    { once: true },
  );
}

function watchAuthFields() {
  document.querySelectorAll<HTMLInputElement>(".auth input").forEach((input) => {
    input.addEventListener("blur", () => {
      if (!input.value && !input.required) return;
      const wrap = input.closest(".field-wrap");
      if (!wrap) return;
      const empty = input.required && !input.value.trim();
      const badEmail = input.type === "email" && !!input.value && !/^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/.test(input.value.trim());
      const short = input.minLength > 0 && !!input.value && input.value.length < input.minLength;
      wrap.classList.toggle("invalid", Boolean(empty || badEmail || short));
    });
  });
}

function scorePassword(v: string) {
  let s = 0;
  if (v.length >= 8) s++;
  if (/[A-Z]/.test(v) && /[a-z]/.test(v)) s++;
  if (/\d/.test(v)) s++;
  if (/[^A-Za-z0-9]/.test(v)) s++;
  if (!v) s = 0;
  else if (v.length < 8) s = Math.min(s, 1) || 1;
  return s;
}

async function loadProviders(): Promise<Providers> {
  const res = await fetch("/api/v1/auth/providers", { credentials: "include" });
  if (!res.ok) return {};
  return (await res.json()) as Providers;
}

async function postJson(path: string, body: unknown) {
  const csrfRes = await fetch("/api/v1/auth/csrf", { credentials: "include" });
  const csrf = (await csrfRes.json().catch(() => null)) as { token?: string } | null;
  if (!csrf?.token) throw new LorxApiError(csrfRes.status, "csrf_unavailable", "Couldn't reach Lorx. Try again.", "");
  const res = await fetch(path, {
    method: "POST",
    credentials: "include",
    headers: { "content-type": "application/json", "x-csrf-token": csrf.token },
    body: JSON.stringify(body),
  });
  if (res.ok) return;
  const payload = (await res.json().catch(() => null)) as { error?: { code?: string; message?: string; request_id?: string; fields?: Record<string, string> } } | null;
  throw new LorxApiError(res.status, payload?.error?.code ?? "unknown", payload?.error?.message ?? `HTTP ${res.status}`, payload?.error?.request_id ?? "", payload?.error?.fields ?? {});
}

export default function init({ setTimeout, setInterval, clearInterval }: PageTimers) {
  const $ = <T extends Element = HTMLElement>(s: string) => document.querySelector<T>(s);
  const $$ = <T extends Element = HTMLElement>(s: string) => [...document.querySelectorAll<T>(s)];
  const params = new URLSearchParams(location.search);
  const goBack = returnPath(params);
  watchAuthFields();

  const views = {
    signin: $("[data-signin-view]")!,
    reset: $("[data-reset-view]")!,
    sent: $("[data-reset-sent]")!,
    next: $("[data-new-password]")!,
    resetDone: $("[data-reset-done]")!,
    signup: $("[data-signup-view]")!,
    oauth: $("[data-oauth-view]")!,
  };

  const setArt = (kind: "signin" | "signup" | "success" | "recovery") => {
    const art = $(".art")!;
    const copy = {
      signin: ["Welcome back", "Fast CI you can trust.", "Steps that already passed are skipped, and every run shows what ran, what was skipped, and the logs.", "signin"],
      signup: ["Get started", "Your result, sooner.", "bit run uses the same engine on your machine as on your runners. Push, and only what changed runs.", "signup"],
      success: ["You’re in", "One engine, laptop to runner.", "Install bit, add Lorx as a remote and push. Steps that already passed are skipped.", "signup"],
      recovery: ["Account recovery", "Fast CI you can trust.", "Steps that already passed are skipped, and every run shows what ran, what was skipped, and the logs.", "signin"],
    }[kind];
    art.dataset.art = kind;
    $("[data-art-eyebrow]")!.textContent = copy[0];
    const title = $("[data-art-title]")!;
    const accent = kind === "signup" ? "sooner." : kind === "success" ? "runner." : "trust.";
    const leadIn = kind === "signup" ? "Your result, " : kind === "success" ? "One engine, laptop to " : "Fast CI you can ";
    title.replaceChildren(document.createTextNode(leadIn), Object.assign(document.createElement("em"), { textContent: accent }));
    $("[data-art-lead]")!.textContent = copy[2];
    const signinArt = $<HTMLImageElement>("[data-art-signin]")!;
    const signupArt = $<HTMLImageElement>("[data-art-signup]")!;
    signinArt.hidden = copy[3] !== "signin";
    signupArt.hidden = copy[3] !== "signup";
  };

  const show = (name: keyof typeof views) => {
    for (const [key, el] of Object.entries(views)) el.hidden = key !== name;
    if (name === "signup") setArt($("[data-done]")!.hidden ? "signup" : "success");
    else if (name === "signin" || name === "oauth") setArt(name === "oauth" ? "signup" : "signin");
    else setArt("recovery");
    window.scrollTo({ top: 0 });
  };

  const banner = (name: string, text: string) => {
    const el = $<HTMLElement>(`[data-banner="${name}"]`);
    if (!el) {
      toast(text);
      return;
    }
    el.hidden = !text;
    el.textContent = text;
  };

  const initial = document.querySelector<HTMLElement>("[data-auth-initial]")?.dataset.authInitial;
  const wantsSignin = location.hash === "#signin" || location.hash.startsWith("#reset") || initial === "signin";
  show(wantsSignin ? "signin" : "signup");

  addEventListener("hashchange", () => {
    if (location.hash === "#signin") show("signin");
  });

  const plan = params.get("plan");
  if (plan) {
    const r = $<HTMLInputElement>(`input[name="plan"][value="${CSS.escape(plan)}"]`);
    if (r && !r.disabled) r.checked = true;
  }
  if (params.get("type") === "team") $<HTMLInputElement>('input[name="type"][value="team"]')!.checked = true;

  const authError = params.get("error");
  if (authError) {
    show("signin");
    banner("signin", AUTH_ERRORS[authError] ?? "Sign-in failed. Try again.");
  }

  const company = $("[data-company]")!;
  const kind = () => $<HTMLInputElement>('input[name="type"]:checked')!.value;
  const syncType = () => {
    const team = kind() === "team";
    company.hidden = !team;
    const input = $<HTMLInputElement>("#r-company")!;
    input.required = team;
  };
  $$('input[name="type"]').forEach((r) => r.addEventListener("change", syncType));
  syncType();

  $$<HTMLButtonElement>("[data-eye]").forEach((b) =>
    b.addEventListener("click", () => {
      const i = document.getElementById(b.dataset.eye!) as HTMLInputElement;
      const reveal = i.type === "password";
      i.type = reveal ? "text" : "password";
      b.setAttribute("aria-pressed", String(reveal));
      b.setAttribute("aria-label", reveal ? "Hide password" : "Show password");
    }),
  );

  const pw = $<HTMLInputElement>("#r-pw")!;
  const meter = $<HTMLElement>(".strength")!;
  const lbl = $("#pw-lbl")!;
  pw.addEventListener("input", () => {
    const s = scorePassword(pw.value);
    meter.dataset.s = String(s);
    lbl.textContent = ["Use 8+ characters with a mix of letters, numbers and symbols.", "Weak password", "Fair password", "Good password", "Strong password"][s];
  });
  const np = $<HTMLInputElement>("#np-pw");
  np?.addEventListener("input", () => {
    const m = $<HTMLElement>("[data-np-meter]");
    if (m) m.dataset.s = String(scorePassword(np.value));
  });

  const inputs = {
    name: $<HTMLInputElement>("#r-first"),
    username: $<HTMLInputElement>("#r-last"),
    team_name: $<HTMLInputElement>("#r-company"),
    email: $<HTMLInputElement>("#r-email"),
    password: $<HTMLInputElement>("#r-pw"),
  };

  const steps = $$<HTMLFormElement>("[data-step]");
  const bars = $$("[data-p]");
  const titles = [
    ["Create your Lorx account", "It takes a minute. Then add Lorx as a remote and push."],
    ["Choose your plan", "Start on Free. Move to Pro the day it opens."],
    ["Verify your email", ""],
  ];
  let cur = 1;
  let timerId: number | undefined;
  const otp = $$<HTMLInputElement>("[data-otp] input");
  const resend = $<HTMLButtonElement>("[data-resend]")!;
  const timer = $("[data-timer]")!;

  const startCountdown = (button: HTMLButtonElement, label: HTMLElement, seconds: number) => {
    let t = seconds;
    button.disabled = true;
    clearInterval(timerId);
    label.textContent = `in ${t}s`;
    timerId = setInterval(() => {
      t--;
      label.textContent = t ? `in ${t}s` : "";
      if (!t) {
        clearInterval(timerId);
        button.disabled = false;
      }
    }, 1000);
  };

  const paintSteps = (n: number) => {
    bars.forEach((b) => {
      const i = Number(b.dataset.p);
      b.classList.toggle("done", i < n);
      if (i === n) b.setAttribute("aria-current", "step");
      else b.removeAttribute("aria-current");
      const mark = b.querySelector("span");
      if (mark) mark.textContent = i < n ? "✓" : String(i).padStart(2, "0");
    });
  };

  const go = (n: number) => {
    cur = n;
    steps.forEach((f) => (f.hidden = Number(f.dataset.step) !== n));
    paintSteps(n);
    $("[data-step-title]")!.textContent = titles[n - 1][0];
    $("[data-step-sub]")!.textContent = titles[n - 1][1];
    $("[data-step-sub]")!.hidden = n === 3;
    if (n === 3) {
      $("[data-email-echo]")!.textContent = inputs.email!.value.trim();
      startCountdown(resend, timer, 30);
      setTimeout(() => otp[0]?.focus(), 30);
    }
    window.scrollTo({ top: 0 });
  };

  $$("[data-back]").forEach((b) => b.addEventListener("click", () => go(cur - 1)));
  $("[data-change-email]")?.addEventListener("click", () => go(1));

  const busy = (form: HTMLFormElement, on: boolean) => {
    form.querySelectorAll<HTMLButtonElement>("button[type=submit]").forEach((b) => (b.disabled = on));
  };

  const githubToken = params.get("github_token");
  const googleToken = params.get("google_token");
  const oauthToken = githubToken || googleToken;
  const oauthProvider = googleToken ? "google" : githubToken ? "github" : "";
  if (oauthToken) {
    const clean = new URL(location.href);
    clean.searchParams.delete("github_token");
    clean.searchParams.delete("google_token");
    history.replaceState(history.state, "", clean);
    const label = oauthProvider === "google" ? "Google" : "GitHub";
    const githubBadge = $("[data-oauth-github]");
    const googleBadge = $("[data-oauth-google]");
    if (githubBadge) githubBadge.hidden = oauthProvider === "google";
    if (googleBadge) googleBadge.hidden = oauthProvider !== "google";
    $("[data-oauth-sub]")!.textContent = `${label} verified your email. Pick how you’ll appear on Lorx.`;
    $("[data-oauth-hint]")!.textContent = `Suggested from your ${label} account. You can change it.`;
    const user = $<HTMLInputElement>("#oauth-username")!;
    const name = $<HTMLInputElement>("#oauth-name")!;
    user.value = params.get("username") ?? "";
    name.value = params.get("name") ?? "";
    show("oauth");
  }

  const signup = async (form: HTMLFormElement) => {
    busy(form, true);
    banner("signup", "");
    try {
      unwrap(
        await api().POST("/api/v1/auth/signup", {
          body: {
            kind: kind(),
            name: inputs.name!.value.trim(),
            username: inputs.username!.value.trim(),
            team_name: kind() === "team" ? inputs.team_name!.value.trim() : null,
            email: inputs.email!.value.trim(),
            password: inputs.password!.value,
            plan: $<HTMLInputElement>('input[name="plan"]:checked')!.value,
            accept_terms: true,
          },
        }),
      );
      go(3);
    } catch (e) {
      if (e instanceof LorxApiError && e.code === "validation_failed") {
        go(1);
        const [first] = Object.entries(e.fields);
        if (first) fieldError(inputs[first[0] as keyof typeof inputs] ?? null, first[1]);
        else banner("signup", e.message);
      } else {
        banner("signup", message(e));
      }
    } finally {
      busy(form, false);
    }
  };

  const finishOauth = async (form: HTMLFormElement) => {
    busy(form, true);
    banner("oauth", "");
    const body = {
      token: oauthToken!,
      username: $<HTMLInputElement>("#oauth-username")!.value.trim(),
      name: $<HTMLInputElement>("#oauth-name")!.value.trim() || null,
    };
    try {
      if (oauthProvider === "google") await postJson("/api/v1/auth/google/complete", body);
      else {
        unwrap(await api().POST("/api/v1/auth/github/complete", { body }));
      }
      location.href = goBack;
    } catch (e) {
      if (e instanceof LorxApiError && e.code === "validation_failed") {
        const [first] = Object.entries(e.fields);
        fieldError(first?.[0] === "username" ? $<HTMLInputElement>("#oauth-username") : first?.[0] === "name" ? $<HTMLInputElement>("#oauth-name") : null, first ? first[1] : e.message);
      } else {
        banner("oauth", message(e));
      }
    } finally {
      busy(form, false);
    }
  };

  const fillOtp = (raw: string) => {
    const digits = raw.replace(/\D/g, "").slice(0, 6).split("");
    otp.forEach((input, i) => {
      input.value = digits[i] ?? "";
    });
    otp[Math.min(digits.length, 5)]?.focus();
  };

  const verify = async (form: HTMLFormElement) => {
    const code = otp.map((i) => i.value).join("");
    busy(form, true);
    banner("signup", "");
    try {
      unwrap(await api().POST("/api/v1/auth/verify-email", { body: { email: inputs.email!.value.trim(), code } }));
      $("[data-name]")!.textContent = inputs.name!.value.trim();
      $("[data-plan-name]")!.textContent =
        $<HTMLInputElement>('input[name="plan"]:checked')!.value === "pro" ? "Free (you're on the list for Pro)" : "Free";
      $("[data-step-wrap]")!.hidden = true;
      $("[data-done]")!.hidden = false;
      setArt("success");
      clearInterval(timerId);
      setTimeout(() => (location.href = goBack), 2500);
    } catch (e) {
      otp.forEach((i) => (i.value = ""));
      otp[0]?.focus();
      if (e instanceof LorxApiError && e.code === "code_expired") {
        banner("signup", e.message);
        resend.disabled = false;
        clearInterval(timerId);
        timer.textContent = "";
      } else {
        banner("signup", message(e));
      }
    } finally {
      busy(form, false);
    }
  };

  steps.forEach((f) =>
    f.addEventListener("submit", (e) => {
      e.preventDefault();
      if (!validate(f)) {
        f.querySelectorAll<HTMLInputElement>("input").forEach((input) => {
          if (input.getAttribute("aria-invalid") === "true") input.closest(".field-wrap")?.classList.add("invalid");
        });
        return;
      }
      if (cur === 1) return go(2);
      if (cur === 2) return void signup(f);
      void verify(f);
    }),
  );

  otp.forEach((input, index) => {
    input.addEventListener("input", () => {
      const digits = input.value.replace(/\D/g, "");
      if (digits.length > 1) {
        fillOtp(digits);
        return;
      }
      input.value = digits.slice(-1);
      if (input.value && otp[index + 1]) otp[index + 1].focus();
    });
    input.addEventListener("keydown", (e) => {
      if (e.key === "Backspace" && !input.value && otp[index - 1]) otp[index - 1].focus();
      if (e.key === "ArrowLeft" && otp[index - 1]) {
        e.preventDefault();
        otp[index - 1].focus();
      }
      if (e.key === "ArrowRight" && otp[index + 1]) {
        e.preventDefault();
        otp[index + 1].focus();
      }
    });
    input.addEventListener("paste", (e) => {
      const digits = e.clipboardData?.getData("text") ?? "";
      if (!/\d/.test(digits)) return;
      e.preventDefault();
      fillOtp(digits);
    });
  });

  resend.addEventListener("click", async () => {
    try {
      unwrap(await api().POST("/api/v1/auth/resend-code", {}));
      toast("A new code is on its way.");
      startCountdown(resend, timer, 30);
    } catch (e) {
      banner("signup", message(e));
    }
  });

  const signinForm = $<HTMLFormElement>("#signin-form")!;
  signinForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (!validate(signinForm)) {
      signinForm.querySelectorAll<HTMLInputElement>("input").forEach((input) => {
        if (input.getAttribute("aria-invalid") === "true") input.closest(".field-wrap")?.classList.add("invalid");
      });
      return;
    }
    busy(signinForm, true);
    banner("signin", "");
    try {
      unwrap(
        await api().POST("/api/v1/auth/signin", {
          body: {
            username_or_email: $<HTMLInputElement>("#s-email")!.value.trim(),
            password: $<HTMLInputElement>("#s-pw")!.value,
            remember: signinForm.querySelector<HTMLInputElement>('input[name="remember"]')?.checked ?? false,
          },
        }),
      );
      location.href = goBack;
    } catch (err) {
      banner("signin", message(err));
      busy(signinForm, false);
    }
  });

  const openForgot = () => {
    show("reset");
    const resetEmail = $<HTMLInputElement>("#rs-email")!;
    resetEmail.value = $<HTMLInputElement>("#s-email")!.value;
    resetEmail.focus();
  };
  $("[data-forgot]")!.addEventListener("click", openForgot);
  $$("[data-back-signin]").forEach((b) => b.addEventListener("click", () => show("signin")));
  $("[data-reset-again]")?.addEventListener("click", openForgot);

  const resetForm = $<HTMLFormElement>("#reset-form")!;
  const resetResend = $<HTMLButtonElement>("[data-reset-resend]");
  const resetTimer = $("[data-reset-timer]");
  const sendReset = async (email: string) => {
    unwrap(await api().POST("/api/v1/auth/password/forgot", { body: { email } }));
    $("[data-reset-email]")!.textContent = email;
    show("sent");
    if (resetResend && resetTimer) startCountdown(resetResend, resetTimer, 60);
  };
  resetForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (!validate(resetForm)) {
      resetForm.querySelectorAll<HTMLInputElement>("input").forEach((input) => {
        if (input.getAttribute("aria-invalid") === "true") input.closest(".field-wrap")?.classList.add("invalid");
      });
      return;
    }
    busy(resetForm, true);
    banner("reset", "");
    try {
      await sendReset($<HTMLInputElement>("#rs-email")!.value.trim());
    } catch (err) {
      banner("reset", message(err));
    } finally {
      busy(resetForm, false);
    }
  });
  resetResend?.addEventListener("click", async () => {
    const email = $("[data-reset-email]")!.textContent?.trim() ?? "";
    if (!email) return;
    try {
      await sendReset(email);
      toast("If that address has an account, a new link is on its way.");
    } catch (err) {
      toast(message(err));
    }
  });

  const hashToken = /^#reset=([^&]+)/.exec(location.hash)?.[1];
  const resetToken = hashToken ? decodeURIComponent(hashToken) : params.get("reset");
  if (resetToken) {
    const clean = new URL(location.href);
    clean.searchParams.delete("reset");
    clean.hash = "";
    history.replaceState(history.state, "", clean);
    show("next");
    np?.focus();
    const newForm = $<HTMLFormElement>("#new-password-form")!;
    $("[data-np-cancel]")!.addEventListener("click", () => show("signin"));
    newForm.addEventListener("submit", async (e) => {
      e.preventDefault();
      if (!validate(newForm)) {
        np?.closest(".field-wrap")?.classList.add("invalid");
        return;
      }
      busy(newForm, true);
      banner("new-password", "");
      try {
        unwrap(await api().POST("/api/v1/auth/password/reset", { body: { token: resetToken, password: np!.value } }));
        show("resetDone");
      } catch (err) {
        busy(newForm, false);
        if (err instanceof LorxApiError && err.fields.password) fieldError(np, err.fields.password);
        else if (err instanceof LorxApiError && err.code === "invalid_token") {
          show("signin");
          banner("signin", AUTH_ERRORS.reset_expired);
        } else {
          banner("new-password", message(err));
        }
      }
    });
  }

  $<HTMLFormElement>("#oauth-form")!.addEventListener("submit", (e) => {
    e.preventDefault();
    const form = e.currentTarget as HTMLFormElement;
    if (!validate(form)) return;
    void finishOauth(form);
  });

  const syncSocial = (providers: Providers) => {
    $$<HTMLElement>("[data-social]").forEach((row) => {
      const github = row.querySelector<HTMLButtonElement>("[data-github]");
      const google = row.querySelector<HTMLButtonElement>("[data-google]");
      if (github) github.hidden = !providers.github;
      if (google) google.hidden = !providers.google;
      const any = Boolean(providers.github || providers.google);
      row.hidden = !any;
      row.classList.toggle("one", Number(Boolean(providers.github)) + Number(Boolean(providers.google)) === 1);
      const divider = row.nextElementSibling as HTMLElement | null;
      if (divider?.hasAttribute("data-alt-divider")) divider.hidden = !any;
    });
  };
  syncSocial({});
  loadProviders()
    .then(syncSocial)
    .catch(() => syncSocial({}));

  const startProvider = (provider: "github" | "google") => async (e: Event) => {
    e.preventDefault();
    try {
      const providers = await loadProviders();
      syncSocial(providers);
      if (!providers[provider]) return;
      location.href = `/api/v1/auth/${provider}/start?return_to=${encodeURIComponent(goBack)}`;
    } catch (err) {
      toast(message(err));
    }
  };
  $$("[data-github]").forEach((b) => b.addEventListener("click", startProvider("github")));
  $$("[data-google]").forEach((b) => b.addEventListener("click", startProvider("google")));
}
