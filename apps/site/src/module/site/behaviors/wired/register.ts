// The register / sign-in page, wired to lorx-server. It keeps the design's interactions (the
// step bar, the password meter, the one-time-code boxes, the tabs) and replaces the prototype's
// toasts with the real calls. Every error the API gives lands on the field it names, or in the
// design's toast.
//
// Deep links: #signin, ?plan=, ?type= (as the design), plus
// - ?return=/path: where to go after signing in (a path on this site);
// - ?error=<code>: an outcome of "Continue with GitHub" or Google;
// - ?github_token=…&username=…&name=…: finish signing up with GitHub (choose a username);
// - ?google_token=…&username=…&name=…: finish signing up with Google (choose a username);
// - #reset=<token>: choose a new password (the link in a reset email, via /reset-password).

import { api, LorxApiError, unwrap } from "@/lib/api";
import type { PageTimers } from "@/lib/wire-page";
import { toast, validate } from "../site";

/** Show a field error only after the person leaves the field or submits. */
function watchAuthFields() {
  document.querySelectorAll<HTMLInputElement>(".auth-card input").forEach((input) => {
    input.addEventListener("blur", () => {
      if (!input.value && !input.required) return;
      const wrap = input.closest(".field-wrap");
      if (!wrap) return;
      const empty = input.required && !input.value.trim();
      const badEmail = input.type === "email" && input.value && !/^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/.test(input.value.trim());
      const short = input.minLength > 0 && input.value && input.value.length < input.minLength;
      wrap.classList.toggle("invalid", Boolean(empty || badEmail || short));
    });
  });
}

const GITHUB_ERRORS: Record<string, string> = {
  github_state: "That GitHub sign-in expired or was already used. Try again.",
  github_denied: "GitHub sign-in was cancelled.",
  github_email_exists:
    "Your GitHub email already has a Lorx account. Sign in with your password, then link GitHub in account settings.",
  github_no_verified_email:
    "Verify your email address on GitHub first, then try again.",
  github_failed: "GitHub sign-in failed. Try again.",
  github_unreachable: "Couldn't reach GitHub. Try again in a moment.",
  google_state: "That Google sign-in expired or was already used. Try again.",
  google_denied: "Google sign-in was cancelled.",
  google_email_exists:
    "Your Google email already has a Lorx account. Sign in with your password, then link Google in account settings.",
  google_no_verified_email:
    "Verify your email address on Google first, then try again.",
  google_failed: "Google sign-in failed. Try again.",
  google_unreachable: "Couldn't reach Google. Try again in a moment.",
  account_disabled: "That account is disabled.",
  signup_closed: "This server creates accounts by invitation only.",
  reset_expired:
    'That reset link has expired or was already used. Choose "Forgot password?" to get a new one.',
};

/**
 * ?return, if it is a path on this site; otherwise the dashboard. Resolved with the URL parser
 * rather than prefix checks, because browsers strip tabs and newlines and read `\` as `/`, so
 * `/\t/evil.example` and `/\\evil.example` both navigate off-site.
 */
function returnPath(params: URLSearchParams): string {
  const r = params.get("return") ?? "";
  if (!r.startsWith("/")) return "/dashboard";
  try {
    const u = new URL(r, location.origin);
    // The parser also collapses dot segments, so `/.//evil.example` has this origin but the
    // path `//evil.example`, which is protocol-relative again once navigated to.
    if (u.origin === location.origin && !u.pathname.startsWith("//"))
      return `${u.pathname}${u.search}${u.hash}`;
  } catch {
    // not a URL at all
  }
  return "/dashboard";
}

function message(e: unknown): string {
  if (e instanceof LorxApiError) {
    return e.code === "rate_limited"
      ? "Too many attempts. Wait a moment and try again."
      : e.message;
  }
  return "Something went wrong. Check your connection and try again.";
}

/** Shows an API field error on its input, cleared as soon as the person edits it. */
function fieldError(input: HTMLInputElement | null, text: string) {
  if (!input) {
    toast(text);
    return;
  }
  input.setCustomValidity(text);
  input.reportValidity();
  input.addEventListener("input", () => input.setCustomValidity(""), {
    once: true,
  });
}

export default function init({
  setTimeout,
  setInterval,
  clearInterval,
}: PageTimers) {
  const $ = <T extends Element = HTMLElement>(s: string) =>
    document.querySelector<T>(s);
  const $$ = <T extends Element = HTMLElement>(s: string) => [
    ...document.querySelectorAll<T>(s),
  ];
  const params = new URLSearchParams(location.search);
  const goBack = returnPath(params);
  watchAuthFields();

  // deep links, as the design
  const initial = document.querySelector<HTMLElement>("[data-auth-initial]")?.dataset.authInitial;
  if (location.hash === "#signin" || initial === "signin") $("#tab-signin")?.click();
  if (initial === "signup" && location.hash !== "#signin" && !location.hash.startsWith("#reset")) $("#tab-create")?.click();
  addEventListener("hashchange", () => {
    if (location.hash === "#signin") $("#tab-signin")?.click();
  });
  const plan = params.get("plan");
  if (plan) {
    const r = $<HTMLInputElement>(
      `input[name="plan"][value="${CSS.escape(plan)}"]`,
    );
    if (r && !r.disabled) r.checked = true;
  }
  if (params.get("type") === "team")
    $<HTMLInputElement>('input[name="type"][value="team"]')!.checked = true;
  const githubError = params.get("error");
  if (githubError) {
    $("#tab-signin")?.click();
    toast(GITHUB_ERRORS[githubError] ?? "Sign-in failed. Try again.");
  }

  // business toggles company field
  const company = $("[data-company]")!;
  const kind = () => $<HTMLInputElement>('input[name="type"]:checked')!.value;
  const syncType = () => {
    company.hidden = kind() !== "team";
  };
  $$('input[name="type"]').forEach((r) =>
    r.addEventListener("change", syncType),
  );
  syncType();

  // password reveal + strength
  $$<HTMLButtonElement>("[data-eye]").forEach((b) =>
    b.addEventListener("click", () => {
      const i = document.getElementById(b.dataset.eye!) as HTMLInputElement;
      const show = i.type === "password";
      i.type = show ? "text" : "password";
      b.setAttribute("aria-pressed", String(show));
      b.setAttribute("aria-label", show ? "Hide password" : "Show password");
    }),
  );
  const pw = $<HTMLInputElement>("#r-pw")!;
  const meter = $<HTMLElement>(".strength")!;
  const lbl = $("#pw-lbl")!;
  pw.addEventListener("input", () => {
    const v = pw.value;
    let s = 0;
    if (v.length >= 8) s++;
    if (/[A-Z]/.test(v) && /[a-z]/.test(v)) s++;
    if (/\d/.test(v)) s++;
    if (/[^A-Za-z0-9]/.test(v)) s++;
    if (!v) s = 0;
    else if (v.length < 8) s = Math.min(s, 1) || 1;
    meter.dataset.s = String(s);
    lbl.textContent = [
      "Use 8+ characters with a mix of letters, numbers and symbols.",
      "Weak password",
      "Fair password",
      "Good password",
      "Strong password",
    ][s];
  });

  const inputs = {
    name: $<HTMLInputElement>("#r-first"),
    username: $<HTMLInputElement>("#r-last"),
    team_name: $<HTMLInputElement>("#r-company"),
    email: $<HTMLInputElement>("#r-email"),
    password: $<HTMLInputElement>("#r-pw"),
  };

  // stepper
  const steps = $$<HTMLFormElement>("[data-step]");
  const bars = $$("[data-p]");
  const titles = [
    [
      "Create your Lorx account",
      "It takes a minute. Then add Lorx as a remote and push.",
    ],
    [
      "Choose your plan",
      "Start on Free. Move to Pro the day it opens.",
    ],
    ["Verify your email", "One last step to secure your account."],
  ];
  let cur = 1;
  let timerId: number | undefined;
  const otp = $$<HTMLInputElement>("[data-otp] input");
  const resend = $<HTMLButtonElement>("[data-resend]")!;
  const timer = $("[data-timer]")!;
  const startTimer = () => {
    let t = 30;
    resend.disabled = true;
    clearInterval(timerId);
    timer.textContent = `in ${t}s`;
    timerId = setInterval(() => {
      t--;
      timer.textContent = t ? `in ${t}s` : "";
      if (!t) {
        clearInterval(timerId);
        resend.disabled = false;
      }
    }, 1000);
  };
  const go = (n: number) => {
    cur = n;
    steps.forEach((f) => (f.hidden = Number(f.dataset.step) !== n));
    bars.forEach((b) => b.classList.toggle("on", Number(b.dataset.p) <= n));
    $("[data-step-title]")!.textContent = titles[n - 1][0];
    $("[data-step-sub]")!.textContent = titles[n - 1][1];
    if (n === 3) {
      $("[data-email-echo]")!.textContent = inputs.email!.value.trim();
      startTimer();
      setTimeout(() => otp[0]?.focus(), 30);
    }
    window.scrollTo({ top: 0, behavior: "smooth" });
  };
  $$("[data-back]").forEach((b) =>
    b.addEventListener("click", () => go(cur - 1)),
  );

  const busy = (form: HTMLFormElement, on: boolean) => {
    form
      .querySelectorAll<HTMLButtonElement>(
        "button[type=submit], button:not([type])",
      )
      .forEach((b) => (b.disabled = on));
  };

  // Provider sign-up: choose a username, then finish (no email or password: the provider vouched).
  const githubToken = params.get("github_token");
  const googleToken = params.get("google_token");
  const providerToken = githubToken ?? googleToken;
  if (providerToken) {
    // Keep the one-time token out of the address bar and history once it is read.
    const clean = new URL(location.href);
    clean.searchParams.delete("github_token");
    clean.searchParams.delete("google_token");
    history.replaceState(history.state, "", clean);
    $("#tab-create")?.click();
    for (const hide of [inputs.email, inputs.password]) {
      const field = hide?.closest<HTMLElement>(".field") ?? hide?.parentElement;
      if (field) field.hidden = true;
      if (hide) hide.required = false;
    }
    $<HTMLElement>(".strength")
      ?.closest<HTMLElement>(".field")
      ?.setAttribute("hidden", "");
    $$<HTMLInputElement>('input[name="type"]').forEach((r) =>
      r.closest<HTMLElement>("label")?.setAttribute("hidden", ""),
    );
    if (inputs.name) inputs.name.value = params.get("name") ?? "";
    if (inputs.username) inputs.username.value = params.get("username") ?? "";
    $("[data-step-title]")!.textContent = "Choose your username";
    $("[data-step-sub]")!.textContent = googleToken
      ? "Google verified your email. Pick how you'll appear on Lorx."
      : "GitHub verified your email. Pick how you'll appear on Lorx.";
  }

  const signup = async (form: HTMLFormElement) => {
    busy(form, true);
    try {
      unwrap(
        await api().POST("/api/v1/auth/signup", {
          body: {
            kind: kind(),
            name: inputs.name!.value.trim(),
            username: inputs.username!.value.trim(),
            team_name:
              kind() === "team" ? inputs.team_name!.value.trim() : null,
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
        const fields = e.fields;
        const [first] = Object.entries(fields);
        if (first)
          fieldError(inputs[first[0] as keyof typeof inputs] ?? null, first[1]);
        else toast(e.message);
      } else {
        toast(message(e));
      }
    } finally {
      busy(form, false);
    }
  };

  const finishGithub = async (form: HTMLFormElement) => {
    busy(form, true);
    try {
      unwrap(
        googleToken
          ? await api().POST("/api/v1/auth/google/complete", {
              body: {
                token: googleToken,
                username: inputs.username!.value.trim(),
                name: inputs.name!.value.trim() || null,
              },
            })
          : await api().POST("/api/v1/auth/github/complete", {
              body: {
                token: githubToken!,
                username: inputs.username!.value.trim(),
                name: inputs.name!.value.trim() || null,
              },
            }),
      );
      location.href = goBack;
    } catch (e) {
      if (e instanceof LorxApiError && e.code === "validation_failed") {
        const fields = e.fields;
        const [first] = Object.entries(fields);
        fieldError(
          first ? (inputs[first[0] as keyof typeof inputs] ?? null) : null,
          first ? first[1] : e.message,
        );
      } else {
        toast(message(e));
      }
    } finally {
      busy(form, false);
    }
  };

  const verify = async (form: HTMLFormElement) => {
    const code = otp.map((i) => i.value).join("");
    busy(form, true);
    try {
      unwrap(
        await api().POST("/api/v1/auth/verify-email", {
          body: { email: inputs.email!.value.trim(), code },
        }),
      );
      $("[data-name]")!.textContent = inputs.name!.value.trim();
      $("[data-plan-name]")!.textContent =
        $<HTMLInputElement>('input[name="plan"]:checked')!.value === "pro"
          ? "Free (you're on the list for Pro)"
          : "Free";
      $("[data-step-wrap]")!.hidden = true;
      $("[data-done]")!.hidden = false;
      clearInterval(timerId);
      setTimeout(() => (location.href = goBack), 2500);
    } catch (e) {
      otp.forEach((i) => (i.value = ""));
      otp[0]?.focus();
      if (e instanceof LorxApiError && e.code === "code_expired") {
        toast(e.message);
        resend.disabled = false;
        clearInterval(timerId);
        timer.textContent = "";
      } else {
        toast(message(e));
      }
    } finally {
      busy(form, false);
    }
  };

  steps.forEach((f) =>
    f.addEventListener("submit", (e) => {
      e.preventDefault();
      if (!validate(f)) return;
      if (providerToken) return void finishGithub(f);
      if (cur === 1) return go(2);
      if (cur === 2) return void signup(f);
      void verify(f);
    }),
  );

  // OTP behaviour, as the design
  otp.forEach((i, k) => {
    i.addEventListener("input", () => {
      i.value = i.value.replace(/\D/g, "").slice(-1);
      if (i.value && otp[k + 1]) otp[k + 1].focus();
    });
    i.addEventListener("keydown", (e) => {
      if (e.key === "Backspace" && !i.value && otp[k - 1]) otp[k - 1].focus();
    });
    i.addEventListener("paste", (e) => {
      const d = (e.clipboardData?.getData("text").match(/\d/g) || []).slice(
        0,
        6,
      );
      if (!d.length) return;
      e.preventDefault();
      d.forEach((v, j) => {
        if (otp[j]) otp[j].value = v;
      });
      otp[Math.min(d.length, 5)].focus();
    });
  });
  resend.addEventListener("click", async () => {
    try {
      unwrap(await api().POST("/api/v1/auth/resend-code", {}));
      toast("A new code is on its way.");
      startTimer();
    } catch (e) {
      toast(message(e));
    }
  });

  // sign in / reset
  const signinForm = $<HTMLFormElement>("#signin-form")!;
  signinForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (!validate(signinForm)) return;
    busy(signinForm, true);
    try {
      const remember =
        signinForm.querySelector<HTMLInputElement>('input[type="checkbox"]')
          ?.checked ?? false;
      unwrap(
        await api().POST("/api/v1/auth/signin", {
          body: {
            username_or_email: $<HTMLInputElement>("#s-email")!.value.trim(),
            password: $<HTMLInputElement>("#s-pw")!.value,
            remember,
          },
        }),
      );
      location.href = goBack;
    } catch (err) {
      toast(message(err));
      busy(signinForm, false);
    }
  });
  $("[data-forgot]")!.addEventListener("click", () => {
    $("[data-signin-view]")!.hidden = true;
    $("[data-reset-view]")!.hidden = false;
    $<HTMLInputElement>("#rs-email")!.value =
      $<HTMLInputElement>("#s-email")!.value;
    $("#rs-email")!.focus();
  });
  $("[data-back-signin]")!.addEventListener("click", () => {
    $("[data-reset-view]")!.hidden = true;
    $("[data-signin-view]")!.hidden = false;
  });
  const resetForm = $<HTMLFormElement>("#reset-form")!;
  resetForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (!validate(resetForm)) return;
    const email = $<HTMLInputElement>("#rs-email")!.value.trim();
    try {
      unwrap(
        await api().POST("/api/v1/auth/password/forgot", { body: { email } }),
      );
      toast(`If ${email} has an account, a reset link is on its way.`);
      $("[data-back-signin]")!.click();
    } catch (err) {
      toast(message(err));
    }
  });

  // Choose a new password: the second step of a reset, in the reset view. The link in the
  // email carries the token after `#`, which browsers never send to a server; /reset-password
  // hands it here as #reset=<token> (an older ?reset= still works). A form of its own, beside
  // the design's request-a-link form, so either can be shown again.
  const hashToken = /^#reset=([^&]+)/.exec(location.hash)?.[1];
  const resetToken = hashToken ? decodeURIComponent(hashToken) : params.get("reset");
  if (resetToken) {
    const clean = new URL(location.href);
    clean.searchParams.delete("reset");
    clean.hash = "signin";
    history.replaceState(history.state, "", clean);
    $("#tab-signin")?.click();
    const view = $("[data-reset-view]")!;
    const heading = view.querySelector("h1")!;
    const sub = view.querySelector(".sub")!;
    const requestForm = view.querySelector<HTMLFormElement>("#reset-form")!;
    const saved = { heading: heading.textContent, sub: sub.textContent };
    requestForm.insertAdjacentHTML(
      "afterend",
      `<form class="form" id="new-password-form" novalidate>
        <div class="field-wrap">
          <label class="label" for="np-pw">New password</label>
          <input class="input" id="np-pw" type="password" required minlength="8" autocomplete="new-password" />
          <p class="err">Use at least 8 characters.</p>
        </div>
        <div class="form-actions">
          <button type="button" class="btn btn-ghost btn-lg" data-np-cancel>Cancel</button>
          <button class="btn btn-accent btn-lg" type="submit">Set new password</button>
        </div>
      </form>`,
    );
    const form = $<HTMLFormElement>("#new-password-form")!;
    const showSignIn = () => {
      form.remove();
      requestForm.hidden = false;
      heading.textContent = saved.heading;
      sub.textContent = saved.sub;
      view.hidden = true;
      $("[data-signin-view]")!.hidden = false;
    };
    requestForm.hidden = true;
    heading.textContent = "Choose a new password";
    sub.textContent = "It replaces your old one, and signs you out everywhere else.";
    $("[data-signin-view]")!.hidden = true;
    view.hidden = false;
    $<HTMLInputElement>("#np-pw")!.focus();
    form.querySelector("[data-np-cancel]")!.addEventListener("click", showSignIn);
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      if (!validate(form)) return;
      busy(form, true);
      try {
        unwrap(
          await api().POST("/api/v1/auth/password/reset", {
            body: { token: resetToken, password: $<HTMLInputElement>("#np-pw")!.value },
          }),
        );
        showSignIn();
        toast("Password changed. Sign in with your new password.");
        $("#s-email")?.focus();
      } catch (err) {
        busy(form, false);
        if (err instanceof LorxApiError && err.fields.password) {
          fieldError($<HTMLInputElement>("#np-pw"), err.fields.password);
        } else if (err instanceof LorxApiError && err.code === "invalid_token") {
          showSignIn();
          toast(GITHUB_ERRORS.reset_expired);
        } else {
          toast(message(err));
        }
      }
    });
  }

  // Show GitHub only when the server offers it. Passkey sign-in stays hidden until it ships.
  const github = $<HTMLButtonElement>("[data-github]");
  const passkey = $<HTMLButtonElement>("[data-passkey]");
  const divider = $<HTMLElement>("[data-alt-divider]");
  const alt = $<HTMLElement>(".alt");
  const syncAlt = () => {
    const any = [github, passkey].some((button) => button && !button.hidden);
    if (divider) divider.hidden = !any;
    if (alt) alt.hidden = !any;
  };
  if (passkey) passkey.hidden = true;
  if (github) github.hidden = true;
  syncAlt();
  if (github) {
    api()
      .GET("/api/v1/auth/providers", {})
      .then((r) => {
        github.hidden = !unwrap(r).github;
        syncAlt();
      })
      .catch(() => {
        github.hidden = true;
        syncAlt();
      });
    github.addEventListener("click", async (e) => {
      e.preventDefault();
      try {
        const providers = unwrap(await api().GET("/api/v1/auth/providers", {}));
        if (!providers.github) {
          github.hidden = true;
          syncAlt();
          return;
        }
        location.href = `/api/v1/auth/github/start?return_to=${encodeURIComponent(goBack)}`;
      } catch (err) {
        toast(message(err));
      }
    });
  }
}
