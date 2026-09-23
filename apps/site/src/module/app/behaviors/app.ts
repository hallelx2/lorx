// Shared app behaviour, ported from design-source/site/js/app.js.
//
// The app bar, repo header, settings nav, sprite and dialogs from that file are
// React components (components/*). Everything else lives here and runs against
// the server-rendered markup, exactly as the handoff does. Navigation that the
// design does with `location.href = 'x.html'` goes through `navigate(route('x.html'))`.
// If js/app.js changes in the design, port the change here.

import { toast as siteToast } from "@/module/site/behaviors/site";
import { ME } from "../components/Icon";
import { route } from "../routes";

type Navigate = (href: string) => void;

const $ = <T extends Element = HTMLElement>(s: string, r: ParentNode = document) => r.querySelector<T>(s);
const $$ = <T extends Element = HTMLElement>(s: string, r: ParentNode = document) => [...r.querySelectorAll<T>(s)];
const esc = (s: unknown) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
const I = (id: string, cls = "") => `<svg${cls ? ` class="${cls}"` : ""} aria-hidden="true"><use href="#${id}"/></svg>`;
const toast = (m: string) => siteToast(m);
const copy = async (text: string, what = "Copied.") => {
  try {
    await navigator.clipboard.writeText(text);
  } catch {}
  toast(what);
};
const closeMenus = () => {
  $$(".menu").forEach((x) => (x.hidden = true));
  $$("[data-dd]").forEach((x) => x.setAttribute("aria-expanded", "false"));
};

declare global {
  interface Window {
    LorxApp: { $: typeof $; $$: typeof $$; esc: typeof esc; I: typeof I; toast: typeof toast; copy: typeof copy; closeMenus: typeof closeMenus; ME: string };
  }
}

/** Page scripts read `LorxApp` at the top, before any effect of ours has run, so install it on import. */
export function installAppGlobals() {
  window.LorxApp = { $, $$, esc, I, toast, copy, closeMenus, ME };
}
if (typeof window !== "undefined") installAppGlobals();

const REPOS = ["lorx/lorx", "lorx/runner-images", "hallelx2/bit-demo", "lorx/docs", "lorx/review-rules", "hallelx2/dotfiles", "lorx/microvm-snapshots", "design/lorx-web", "lorx/gix-bench", "runner-crew/firecracker-images", "lorx/nats-bridge", "lorx/ci-importer"];

type Item = { g: string; t: string; i: string; h?: string; k?: string; act?: () => void };

/** Wires every shared app behaviour on the current page. Listener cleanup is handled by the caller. */
export function initApp(clientNavigate: Navigate) {
  installAppGlobals();
  // Page scripts read the query once when they run, so a new query on the same page needs a
  // full load (as the design does); other pages use client navigation.
  const navigate: Navigate = (href) => {
    const url = new URL(href, location.href);
    if (url.pathname === location.pathname) location.assign(url.href);
    else clientNavigate(url.pathname + url.search + url.hash);
  };
  const body = document.body;
  // The shell persists across client navigation; reset what a full page load would.
  closeMenus();
  $$<HTMLDialogElement>("dialog[open]").forEach((d) => d.close());
  const palList = $("[data-pal-list]"),
    palInput = $<HTMLInputElement>("#pq");
  if (palList) palList.innerHTML = "";
  if (palInput) palInput.value = "";

  // ?font=urbanist renders the previous type (Urbanist + JetBrains Mono) for before/after comparisons
  if (new URLSearchParams(location.search).get("font") === "urbanist") {
    body.style.setProperty("--font", "'Urbanist', ui-sans-serif, system-ui, sans-serif");
    body.style.setProperty("--mono", "'JetBrains Mono', ui-monospace, monospace");
    body.style.fontWeight = "500";
    body.style.letterSpacing = "0";
  } else {
    body.style.removeProperty("--font");
    body.style.removeProperty("--mono");
    body.style.fontWeight = "";
    body.style.letterSpacing = "";
  }

  // ?repo=owner/name overrides the repo shown in the header, as in the design
  const repoParam = new URLSearchParams(location.search).get("repo");
  if (repoParam && repoParam.includes("/")) {
    const [ro, rn] = repoParam.split("/");
    const own = $(".rhead .own"),
      name = $(".rhead .rname b");
    if (own) own.textContent = ro;
    if (name) name.textContent = rn;
    const av = $(".rhead .rname .av");
    if (av && ro !== "lorx")
      av.outerHTML = `<img src="${ME}" alt="" style="width:28px;height:28px;border-radius:8px;object-fit:cover" />`;
  }

  /* ─── theme ─── */
  const root = document.documentElement,
    tb = $("[data-theme-btn]");
  const lbl = () => tb && tb.setAttribute("aria-label", root.dataset.theme === "dark" ? "Switch to light mode" : "Switch to dark mode");
  const flip = () => {
    root.dataset.theme = root.dataset.theme === "dark" ? "light" : "dark";
    try {
      localStorage.setItem("lorx-theme", root.dataset.theme);
    } catch {}
    lbl();
  };
  tb?.addEventListener("click", flip);
  lbl();

  /* ─── menus ─── */
  document.addEventListener("click", (e) => {
    const t = e.target as Element;
    const b = t.closest<HTMLElement>("[data-dd]");
    if (b) {
      e.stopPropagation();
      const m = document.getElementById(b.dataset.dd!)!,
        open = m.hidden;
      closeMenus();
      m.hidden = !open;
      b.setAttribute("aria-expanded", String(open));
      return;
    }
    if (!t.closest(".menu")) closeMenus();
  });
  document.addEventListener("click", (e) => {
    const t = e.target as HTMLElement;
    if (t.closest("[data-mark-read]")) {
      $(".icon-btn .dot")?.remove();
      closeMenus();
      toast("All notifications marked as read.");
    }
    const mo = t.closest<HTMLElement>("[data-modal]");
    if (mo) {
      e.preventDefault();
      closeMenus();
      (document.getElementById(mo.dataset.modal!) as HTMLDialogElement | null)?.showModal();
    }
    if (t.closest("[data-close]")) t.closest("dialog")?.close();
    if (t.closest("[data-open-keys]")) {
      closeMenus();
      $<HTMLDialogElement>("#keys")!.showModal();
    }
    if (t.tagName === "DIALOG" && t.classList.contains("modal")) (t as HTMLDialogElement).close();
  });

  /* ─── repo header actions ─── */
  document.addEventListener("click", (e) => {
    const t = e.target as Element;
    const s = t.closest<HTMLElement>("[data-star-repo]");
    if (s) {
      const on = s.getAttribute("aria-pressed") !== "true",
        n = $("[data-star-n]", s)!;
      s.setAttribute("aria-pressed", String(on));
      $("span", s)!.textContent = on ? "Starred" : "Star";
      n.textContent = String(+n.textContent! + (on ? 1 : -1));
      s.classList.toggle("btn-dark", on);
      s.classList.toggle("btn-ghost", !on);
    }
    const w = t.closest<HTMLElement>("[data-watch]");
    if (w) {
      const on = w.classList.toggle("on");
      $("span", w)!.textContent = on ? "Watching" : "Watch";
      toast(on ? "You will be notified about everything in lorx/lorx." : "Back to participating and mentions.");
    }
    if (t.closest("[data-fork]")) toast("Forking lorx/lorx to hallelx2/lorx…");
    const ct = t.closest<HTMLElement>("[data-clone-tabs] button");
    if (ct) {
      $$("[data-clone-tabs] button").forEach((x) => x.setAttribute("aria-selected", String(x === ct)));
      $<HTMLInputElement>("[data-clone-v]")!.value = ct.dataset.v!;
    }
  });

  /* ─── copy ─── */
  document.addEventListener("click", (e) => {
    const t = e.target as Element;
    const c = t.closest<HTMLElement>("[data-copy]");
    if (c) copy(c.dataset.copy!, c.dataset.copyMsg || "Copied to clipboard.");
    const cf = t.closest<HTMLElement>("[data-copy-from]");
    if (cf) copy($<HTMLInputElement>(cf.dataset.copyFrom!)!.value, "Copied to clipboard.");
  });

  /* ─── generic widgets ─── */
  // underline / segmented tabs that swap panels: <div data-utabs> buttons[aria-controls]
  $$("[data-utabs]").forEach((list) => {
    const tabs = $$('[role="tab"]', list);
    tabs.forEach((t) =>
      t.addEventListener("click", () => {
        tabs.forEach((x) => {
          x.setAttribute("aria-selected", String(x === t));
          const p = x.getAttribute("aria-controls");
          if (p) document.getElementById(p)!.hidden = x !== t;
        });
        if (t.dataset.hash) history.replaceState(history.state, "", "#" + t.dataset.hash);
      }),
    );
    const want = location.hash.slice(1);
    const hit = tabs.find((t) => t.dataset.hash === want);
    if (hit) hit.click();
  });
  document.addEventListener("click", (e) => {
    const t = e.target as Element;
    const sw = t.closest<HTMLElement>(".switch");
    if (sw) {
      const on = sw.getAttribute("aria-checked") !== "true";
      sw.setAttribute("aria-checked", String(on));
      if (sw.dataset.msg) toast(sw.dataset.msg.split("|")[on ? 0 : 1]);
    }
    const f = t.closest<HTMLElement>("[data-fold]");
    if (f) {
      const d = f.closest(".diff")!;
      d.classList.toggle("folded");
      f.setAttribute("aria-expanded", String(!d.classList.contains("folded")));
    }
    const st = t.closest<HTMLElement>(".lstep > button");
    if (st) {
      const s = st.parentElement!;
      s.classList.toggle("open");
      st.setAttribute("aria-expanded", String(s.classList.contains("open")));
    }
    const r = t.closest<HTMLElement>(".react");
    if (r) {
      const on = r.classList.toggle("on");
      const m = r.textContent!.match(/(\D*)(\d+)/);
      if (m) r.textContent = m[1] + (+m[2] + (on ? 1 : -1));
    }
  });
  document.addEventListener("keydown", (e) => {
    const t = e.target as HTMLElement;
    if ((e.key === "Enter" || e.key === " ") && t.classList?.contains("switch")) {
      e.preventDefault();
      t.click();
    }
  });

  // new repository
  const nr = $<HTMLFormElement>("[data-new-repo]");
  nr?.addEventListener("submit", (e) => {
    const n = $<HTMLInputElement>("#nr-n")!,
      ok = /^[\w.-]{1,100}$/.test(n.value.trim());
    n.setAttribute("aria-invalid", String(!ok));
    $("[data-nr-err]")!.hidden = ok;
    if (!ok) {
      e.preventDefault();
      n.focus();
      return;
    }
    const full = `${$<HTMLSelectElement>("#nr-o")!.value}/${n.value.trim()}`;
    toast(`Created ${full}.`);
    nr.reset();
    setTimeout(() => navigate(route(`repo-new.html?repo=${encodeURIComponent(full)}`)), 500);
  });

  /* ─── command palette ─── */
  const pal = $<HTMLDialogElement>("#pal")!,
    pq = $<HTMLInputElement>("#pq")!,
    plist = $("[data-pal-list]")!;
  const ITEMS: Item[] = [
    { g: "Pages", t: "Dashboard", i: "d-home", h: "dashboard.html", k: "g d" },
    { g: "Pages", t: "Code · lorx/lorx", i: "i-code", h: "repo.html", k: "g r" },
    { g: "Pages", t: "Change requests", i: "i-cr", h: "change-requests.html", k: "g c" },
    { g: "Pages", t: "Issues", i: "d-issue", h: "issues.html", k: "g i" },
    { g: "Pages", t: "Projects", i: "i-doc", h: "projects.html", k: "g p" },
    { g: "Pages", t: "Actions", i: "i-actions", h: "actions.html", k: "g a" },
    { g: "Pages", t: "Workflows and templates", i: "d-template", h: "workflows.html" },
    { g: "Pages", t: "Secrets and variables", i: "d-key", h: "settings-secrets.html" },
    { g: "Pages", t: "Access and collaborators", i: "i-users", h: "settings-access.html" },
    { g: "Pages", t: "Branch and review rules", i: "d-shield", h: "settings-rules.html" },
    { g: "Pages", t: "Inbox", i: "d-bell", h: "inbox.html", k: "g n" },
    { g: "Pages", t: "Search everything", i: "i-search", h: "search.html", k: "g s" },
    { g: "Pages", t: "Open a change request", i: "i-cr", h: "compare.html" },
    { g: "Pages", t: "Releases", i: "d-tag", h: "releases.html" },
    { g: "Pages", t: "Your settings", i: "d-gear", h: "settings-account.html" },
    { g: "Pages", t: "Access tokens", i: "d-lock", h: "settings-account.html#tokens" },
    { g: "Pages", t: "lorx organisation settings", i: "d-shield", h: "settings-org.html" },
    { g: "Pages", t: "Sign in bit on a device", i: "i-terminal", h: "device.html" },
    { g: "Pages", t: "Agent sessions", i: "d-agent", h: "agents.html" },
    { g: "Pages", t: "Runners", i: "i-runner", h: "settings-runners.html" },
    { g: "Pages", t: "Webhooks", i: "d-webhook", h: "settings-webhooks.html" },
    { g: "Pages", t: "Repository settings", i: "d-gear", h: "settings-general.html" },
    { g: "Pages", t: "Your profile", i: "i-users", h: "profile.html" },
    { g: "Pages", t: "lorx organisation", i: "d-mark", h: "org.html" },
    ...REPOS.map((r) => ({ g: "Repositories", t: r, i: "i-repo", h: "repo.html" })),
    { g: "Issues", t: "LX-123 · Plan jobs from needs", i: "d-issue", h: "issue.html" },
    { g: "Issues", t: "LX-127 · bit ci check error messages", i: "d-issue", h: "issue.html" },
    { g: "Issues", t: "LX-131 · Retry failed leases", i: "d-issue", h: "issue.html" },
    { g: "Change requests", t: "#42 · actions: plan the job graph from needs", i: "i-cr", h: "change-request.html" },
    { g: "Change requests", t: "#45 · retry failed leases with backoff", i: "i-cr", h: "change-request.html" },
    { g: "Runs", t: "ci #318 · feat/dag", i: "i-actions", h: "run.html" },
    { g: "Runs", t: "ci #317 · main · failed", i: "d-fail", h: "run.html?fail" },
    { g: "Commands", t: "New repository", i: "d-plus", act: () => $<HTMLDialogElement>("#new-repo")!.showModal() },
    { g: "Commands", t: "New issue", i: "d-plus", h: "issues.html?new", k: "c" },
    { g: "Commands", t: "Switch theme", i: "d-gear", act: flip, k: "t" },
    { g: "Commands", t: "Keyboard shortcuts", i: "d-dots", act: () => $<HTMLDialogElement>("#keys")!.showModal(), k: "?" },
  ].map((x) => ({ ...x, h: x.h && route(x.h) }));
  let sel = 0,
    cur: Item[] = [];
  const renderPal = () => {
    const q = pq.value.trim().toLowerCase();
    cur = ITEMS.filter((x) => (x.g + " " + x.t).toLowerCase().includes(q)).slice(0, 15);
    if (q) cur.push({ g: "Search", t: `Search everything for “${pq.value.trim()}”`, i: "i-search", h: route(`search.html?q=${encodeURIComponent(pq.value.trim())}`) });
    sel = Math.min(sel, Math.max(cur.length - 1, 0));
    let g = "";
    plist.innerHTML = cur.length
      ? cur
          .map(
            (x, i) =>
              `${x.g !== g ? `<div class="grp">${esc((g = x.g))}</div>` : ""}<a href="${x.h || "#"}" data-i="${i}" aria-selected="${i === sel}">${I(x.i)}${esc(x.t)}${x.k ? `<code>${esc(x.k)}</code>` : ""}</a>`,
          )
          .join("")
      : '<p style="padding:20px;color:var(--muted)">No results.</p>';
    plist.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  };
  const openPal = () => {
    closeMenus();
    pq.value = "";
    sel = 0;
    renderPal();
    pal.showModal();
    pq.focus();
  };
  const choose = (i: number) => {
    const x = cur[i];
    if (!x) return;
    pal.close();
    if (x.act) x.act();
    else navigate(x.h!);
  };
  document.addEventListener("click", (e) => {
    if ((e.target as Element).closest("[data-open-pal]")) openPal();
  });
  pq.addEventListener("input", () => {
    sel = 0;
    renderPal();
  });
  pq.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      sel = Math.min(sel + 1, cur.length - 1);
      renderPal();
    }
    if (e.key === "ArrowUp") {
      e.preventDefault();
      sel = Math.max(sel - 1, 0);
      renderPal();
    }
    if (e.key === "Enter") {
      e.preventDefault();
      choose(sel);
    }
  });
  plist.addEventListener("click", (e) => {
    const a = (e.target as Element).closest<HTMLElement>("[data-i]");
    if (a) {
      e.preventDefault();
      choose(+a.dataset.i!);
    }
  });
  pal.addEventListener("click", (e) => {
    if (e.target === pal) pal.close();
  });

  /* ─── keyboard ─── */
  let gPending = 0;
  const GO: Record<string, string> = { s: "search.html", n: "inbox.html", d: "dashboard.html", r: "repo.html", c: "change-requests.html", i: "issues.html", a: "actions.html", p: "projects.html" };
  document.addEventListener("keydown", (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (pal.open) pal.close();
      else openPal();
      return;
    }
    if (e.key === "Escape") closeMenus();
    const ae = document.activeElement as HTMLElement | null;
    const typing = /INPUT|TEXTAREA|SELECT/.test(ae?.tagName ?? "") || ae?.isContentEditable || $("dialog[open]");
    if (typing || e.metaKey || e.ctrlKey || e.altKey) return;
    if (gPending && GO[e.key]) {
      gPending = 0;
      navigate(route(GO[e.key]));
      return;
    }
    gPending = 0;
    if (e.key === "g") {
      gPending = 1;
      setTimeout(() => (gPending = 0), 900);
    } else if (e.key === "/") {
      e.preventDefault();
      openPal();
    } else if (e.key === "?") $<HTMLDialogElement>("#keys")!.showModal();
    else if (e.key === "t") flip();
    else if (e.key === "c") navigate(route("issues.html?new"));
  });

  /* ─── in-app navigation for links the page scripts write as HTML ─── */
  // Same path, different query: the design reloads the page so its script re-reads the query; do the same.
  document.addEventListener(
    "click",
    (e) => {
      const a = (e.target as Element).closest<HTMLAnchorElement>("a[href]");
      if (!a || e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || a.target) return;
      const url = new URL(a.href, location.href);
      if (url.origin !== location.origin || url.pathname !== location.pathname) return;
      if (url.search === location.search) return; // hash-only: let the browser scroll
      e.preventDefault();
      e.stopPropagation();
      location.assign(url.href);
    },
    true,
  );
  // Plain anchors to another page use client navigation, like the Links React renders.
  document.addEventListener("click", (e) => {
    const a = (e.target as Element).closest<HTMLAnchorElement>("a[href]");
    if (!a || e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || a.target || a.hasAttribute("download")) return;
    const url = new URL(a.href, location.href);
    if (url.origin !== location.origin || url.pathname === location.pathname || /\.[a-z0-9]+$/i.test(url.pathname)) return;
    e.preventDefault();
    navigate(url.pathname + url.search + url.hash);
  });
}
