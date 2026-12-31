// The dashboard's shared behaviour: menus, dialogs, copy buttons, tabs, the command palette, the
// keyboard, the collapsing sidebar and, on a phone, its drawer. It works on the server-rendered
// markup through data attributes, so a view gets all of it without shipping any code of its own.

import { toast as siteToast } from "@/module/site/behaviors/site";
import { api } from "@/lib/api";
import { actionsPath, branchesPath, commitsPath, crsPath, repoPath, repoRulesPath, repoRunnersPath, repoSecretsPath, reviewRulesPath } from "@/lib/paths";
import { crNewPath } from "@/module/cr/format";
import { repoOf } from "../components/nav";
import { toggleSidebar } from "../components/TopBar";

type Navigate = (href: string) => void;

const $ = <T extends Element = HTMLElement>(s: string, r: ParentNode = document) => r.querySelector<T>(s);
const $$ = <T extends Element = HTMLElement>(s: string, r: ParentNode = document) => [...r.querySelectorAll<T>(s)];
const toast = (m: string) => siteToast(m);
const copy = async (text: string, what = "Copied to clipboard.") => {
  try {
    await navigator.clipboard.writeText(text);
    toast(what);
  } catch {
    toast("Your browser didn't allow copying. Select the text and copy it yourself.");
  }
};
const closeMenus = () => {
  $$(".menu").forEach((x) => (x.hidden = true));
  $$("[data-dd]").forEach((x) => x.setAttribute("aria-expanded", "false"));
};

declare global {
  interface Window {
    LorxApp: { $: typeof $; $$: typeof $$; toast: typeof toast; copy: typeof copy; closeMenus: typeof closeMenus };
  }
}

/** Client leaves call `LorxApp` before any effect of ours has run, so install it on import. */
export function installAppGlobals() {
  window.LorxApp = { $, $$, toast, copy, closeMenus };
}
if (typeof window !== "undefined") installAppGlobals();

type Item = { g: string; t: string; h?: string; k?: string; act?: () => void };

/** The account's repositories for the palette, asked for once per page load, on first use. */
let repos: Promise<string[]> | null = null;
function loadRepos(username: string): Promise<string[]> {
  repos ??= api()
    .GET("/api/v1/users/{username}/repos", { params: { path: { username }, query: { limit: 100 } } })
    .then(({ data }) => (data?.items ?? []).filter((r) => !r.deleted_at).map((r) => r.full_name))
    .catch(() => {
      repos = null; // a dropped connection: ask again next time
      return [];
    });
  return repos;
}

/** Wires every shared behaviour on the current page. Listener cleanup is handled by the caller. */
export function initApp(clientNavigate: Navigate) {
  installAppGlobals();
  const navigate: Navigate = (href) => {
    const url = new URL(href, location.href);
    if (url.origin !== location.origin) location.assign(url.href);
    else clientNavigate(url.pathname + url.search + url.hash);
  };
  const root = document.documentElement;
  // The shell persists across client navigation; reset what a full page load would.
  const drawer = (open: boolean) => {
    root.classList.toggle("sb-open", open);
    $$("[data-drawer][aria-controls]").forEach((b) => b.setAttribute("aria-expanded", String(open)));
  };
  closeMenus();
  drawer(false);
  $$<HTMLDialogElement>("dialog[open]").forEach((d) => d.close());

  /* ─── menus, dialogs, drawer ─── */
  document.addEventListener("click", (e) => {
    const t = e.target as HTMLElement;
    const b = t.closest<HTMLElement>("[data-dd]");
    if (b) {
      const m = document.getElementById(b.dataset.dd!)!;
      const open = m.hidden;
      closeMenus();
      m.hidden = !open;
      b.setAttribute("aria-expanded", String(open));
      return;
    }
    // A link or a command in a menu closes it; typing in one (the branch filter) does not.
    if (!t.closest(".menu") || t.closest(".menu > a, .menu > .mi")) closeMenus();
    if (t.closest("[data-drawer]")) drawer(!root.classList.contains("sb-open"));
    const mo = t.closest<HTMLElement>("[data-modal]");
    if (mo) {
      e.preventDefault();
      ($(`#${CSS.escape(mo.dataset.modal!)}`) as HTMLDialogElement | null)?.showModal();
    }
    if (t.closest("[data-close]")) t.closest("dialog")?.close();
    if (t.closest("[data-open-keys]")) $<HTMLDialogElement>("#keys")!.showModal();
    if (t.tagName === "DIALOG" && t.classList.contains("modal")) (t as HTMLDialogElement).close();
  });

  /* ─── copy, clone tabs ─── */
  document.addEventListener("click", (e) => {
    const t = e.target as Element;
    const c = t.closest<HTMLElement>("[data-copy]");
    if (c) void copy(c.dataset.copy!, c.dataset.copyMsg);
    const cf = t.closest<HTMLElement>("[data-copy-from]");
    if (cf) {
      const from = $(cf.dataset.copyFrom!)!;
      void copy(from instanceof HTMLInputElement ? from.value : (from.textContent ?? ""));
    }
    const block = t.closest<HTMLElement>("[data-copy-block]")?.closest(".cb")?.querySelector("pre code, pre");
    if (block) void copy(block.textContent ?? "", "Code copied.");
    const ct = t.closest<HTMLElement>("[data-clone-tabs] button");
    if (ct) {
      $$("button", ct.parentElement!).forEach((x) => {
        x.setAttribute("aria-selected", String(x === ct));
        x.classList.toggle("on", x === ct);
      });
      const v = $("[data-clone-v]")!;
      v.textContent = ct.dataset.show ?? ct.dataset.v!;
      v.title = ct.dataset.v!;
      $("[data-clone-copy]")!.dataset.copy = ct.dataset.v!;
    }
    // A row of the runs ledger opens to show its jobs.
    const x = t.closest<HTMLElement>("[data-expand]");
    if (x) {
      const row = document.getElementById(x.dataset.expand!)!;
      row.hidden = !row.hidden;
      x.setAttribute("aria-expanded", String(!row.hidden));
      x.closest("tr")?.classList.toggle("opened", !row.hidden);
    }
    const f = t.closest<HTMLElement>("[data-fold]");
    if (f) {
      const d = f.closest(".diff, .fdiff")!;
      d.classList.toggle("folded");
      f.setAttribute("aria-expanded", String(!d.classList.contains("folded")));
    }
  });

  /* ─── command palette ─── */
  const pal = $<HTMLDialogElement>("#pal")!;
  const pq = $<HTMLInputElement>("#pq")!;
  const plist = $("[data-pal-list]")!;
  const username = pal.dataset.username ?? "";
  const here = repoOf(location.pathname);
  const items = (names: string[]): Item[] => {
    const out: Item[] = [];
    if (here) {
      const { owner: o, name: r } = here;
      const g = `In ${r}`;
      out.push(
        { g, t: "Code", h: repoPath(o, r), k: "g r" },
        { g, t: "Change requests", h: crsPath(o, r), k: "g c" },
        { g, t: "New change request", h: crNewPath(o, r) },
        { g, t: "Runs", h: actionsPath(o, r), k: "g a" },
        { g, t: "Commits", h: `${repoPath(o, r)}/commits` },
        { g, t: "Branches", h: branchesPath(o, r) },
        { g, t: "Review rules", h: reviewRulesPath(o, r) },
      );
      if (o.toLowerCase() === username.toLowerCase())
        out.push({ g, t: "Branch rules", h: repoRulesPath(o, r) }, { g, t: "Secrets", h: repoSecretsPath(o, r) }, { g, t: "Repository runners", h: repoRunnersPath(o, r) });
    }
    if (username)
      out.push(
        { g: "Pages", t: "Home", h: "/dashboard", k: "g d" },
        { g: "Pages", t: "Repositories", h: "/dashboard/repositories" },
        { g: "Pages", t: "All runs", h: "/actions", k: here ? undefined : "g a" },
        { g: "Pages", t: "All change requests", h: "/change-requests", k: here ? undefined : "g c" },
        { g: "Pages", t: "Runners", h: "/settings/runners" },
        { g: "Pages", t: "Integrations", h: "/settings/integrations" },
        { g: "Pages", t: "Connect GitHub", h: "/settings/integrations/github" },
        { g: "Pages", t: "Settings", h: "/settings/account" },
        { g: "Pages", t: "Access tokens", h: "/settings/account#tokens" },
        { g: "Pages", t: "Approve bit on a device", h: "/device" },
      );
    out.push(...names.map((n) => ({ g: "Repositories", t: n, h: repoPath(...(n.split("/") as [string, string])) })));
    if (username) out.push({ g: "Commands", t: "New repository", h: "/new" });
    out.push({ g: "Commands", t: "Collapse or open the sidebar", act: toggleSidebar, k: "Ctrl \\" }, { g: "Commands", t: "Keyboard shortcuts", act: () => $<HTMLDialogElement>("#keys")!.showModal(), k: "?" });
    return out;
  };
  let all: Item[] = [];
  let cur: Item[] = [];
  let sel = 0;
  const renderPal = () => {
    const words = pq.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    cur = all.filter((x) => words.every((w) => `${x.g} ${x.t}`.toLowerCase().includes(w))).slice(0, 40);
    sel = Math.min(sel, Math.max(cur.length - 1, 0));
    const nodes: Node[] = [];
    cur.forEach((x, i) => {
      if (x.g !== cur[i - 1]?.g) {
        const g = document.createElement("div");
        g.className = "grp";
        g.textContent = x.g;
        nodes.push(g);
      }
      const a = document.createElement("a");
      a.href = x.h ?? "#";
      a.id = `pal-${i}`;
      a.dataset.i = String(i);
      a.setAttribute("role", "option");
      a.setAttribute("aria-selected", String(i === sel));
      a.textContent = x.t;
      if (x.k) {
        const k = document.createElement("code");
        k.textContent = x.k;
        a.append(k);
      }
      nodes.push(a);
    });
    if (!cur.length) {
      const p = document.createElement("p");
      p.textContent = "Nothing matches.";
      nodes.push(p);
    }
    plist.replaceChildren(...nodes);
    pq.setAttribute("aria-activedescendant", cur.length ? `pal-${sel}` : "");
    plist.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  };
  const openPal = () => {
    closeMenus();
    drawer(false);
    pq.value = "";
    sel = 0;
    all = items([]);
    renderPal();
    pal.showModal();
    pq.focus();
    if (username)
      void loadRepos(username).then((names) => {
        all = items(names);
        if (pal.open) renderPal();
      });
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
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) {
      e.preventDefault();
      sel = Math.max(0, Math.min(sel + step, cur.length - 1));
      renderPal();
    } else if (e.key === "Enter") {
      e.preventDefault();
      choose(sel);
    }
  });
  plist.addEventListener("click", (e) => {
    const a = (e.target as Element).closest<HTMLElement>("[data-i]");
    if (!a || e.metaKey || e.ctrlKey || e.shiftKey) return;
    e.preventDefault();
    choose(+a.dataset.i!);
  });
  pal.addEventListener("click", (e) => {
    if (e.target === pal) pal.close();
  });

  /* ─── keyboard ─── */
  let gPending = 0;
  const go: Record<string, string | undefined> = {
    d: "/dashboard",
    r: here ? repoPath(here.owner, here.name) : "/dashboard/repositories",
    c: here ? crsPath(here.owner, here.name) : "/change-requests",
    a: here ? actionsPath(here.owner, here.name) : "/actions",
    h: here ? commitsPath(here.owner, here.name, "").replace(/\/$/, "") : undefined,
  };
  document.addEventListener("keydown", (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (pal.open) pal.close();
      else openPal();
      return;
    }
    if (e.ctrlKey && e.key === "\\") {
      e.preventDefault();
      toggleSidebar();
      return;
    }
    if (e.key === "Escape") {
      closeMenus();
      drawer(false);
    }
    const ae = document.activeElement as HTMLElement | null;
    const typing = /INPUT|TEXTAREA|SELECT/.test(ae?.tagName ?? "") || ae?.isContentEditable || $("dialog[open]");
    if (typing || e.metaKey || e.ctrlKey || e.altKey) return;
    if (gPending && go[e.key]) {
      gPending = 0;
      navigate(go[e.key]!);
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
  });
}
