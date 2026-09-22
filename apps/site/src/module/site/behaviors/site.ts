// Shared site behaviour, ported from design-source/site/js/lorx.js.
//
// The nav, footer and icon sprite from that file are React components
// (components/Nav.tsx, components/Footer.tsx, components/IconSprite.tsx). Everything
// else lives here and runs against the server-rendered markup, exactly as the
// handoff does. If js/lorx.js changes in the design, port the change here.

type Scene = {
  cmd: string;
  cwd?: string;
  branch?: string;
  status?: [string, string];
  dur?: string;
  lines?: { k?: string; i?: string; l?: string; r?: string; d?: number }[];
};

declare global {
  interface Window {
    lorxToast: (msg: string) => void;
    lorxValidate: (scope: Element) => boolean;
    LorxTerm: typeof LorxTerm;
  }
}

const qs = <T extends Element = HTMLElement>(s: string, r: ParentNode = document) => r.querySelector<T>(s);
const qsa = <T extends Element = HTMLElement>(s: string, r: ParentNode = document) => [...r.querySelectorAll<T>(s)];

/* ─── toast ─── */
let toastT: ReturnType<typeof setTimeout> | undefined;
export const toast = (msg: string) => {
  const t = qs(".toast");
  if (!t) return;
  t.textContent = msg;
  t.classList.add("show");
  clearTimeout(toastT);
  toastT = setTimeout(() => t.classList.remove("show"), 3200);
};

/* ─── validation ─── */
const emailOk = (v: string) => /^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/.test(v.trim());
type Field = HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;
const validateField = (el: Field) => {
  const v = el instanceof HTMLInputElement && el.type === "checkbox" ? el.checked : el.value.trim();
  let ok = true;
  const input = el as HTMLInputElement;
  if (el.required && !v) ok = false;
  else if (el.type === "email" && v && !emailOk(v as string)) ok = false;
  else if (input.minLength > 0 && v && (v as string).length < input.minLength) ok = false;
  else if (input.pattern && v && !new RegExp(`^(?:${input.pattern})$`).test(v as string)) ok = false;
  else if (el.dataset.match && v !== (qs<HTMLInputElement>(el.dataset.match)?.value ?? "")) ok = false;
  el.setAttribute("aria-invalid", String(!ok));
  el.closest(".field-wrap")?.classList.toggle("invalid", !ok);
  return ok;
};
export const validate = (scope: Element) => {
  const fields = qsa<Field>("input, select, textarea", scope).filter((e) => !e.disabled && e.closest("[hidden]") === null);
  const res = fields.map(validateField);
  const first = fields[res.indexOf(false)];
  if (first) first.focus();
  return !first;
};

/* ─── terminal player: Warp-style blocks, typed commands, staggered output ─── */
const tesc = (s: unknown) => String(s).replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]!);
const tmd = (s: string) => tesc(s).replace(/\*\*(.+?)\*\*/g, "<b>$1</b>").replace(/`(.+?)`/g, '<span class="hl">$1</span>');
const branchIco =
  '<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="6" cy="5" r="2" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="6" cy="19" r="2" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="18" cy="7" r="2" fill="none" stroke="currentColor" stroke-width="2"/><path d="M6 7v10M18 9c0 5-12 3-12 8" fill="none" stroke="currentColor" stroke-width="2"/></svg>';

export const LorxTerm = {
  mount(el: HTMLElement, o: { scenes: Scene[]; keep?: number; cwd?: string }) {
    const body = el.querySelector<HTMLElement>(".term-body")!;
    const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
    const keep = o.keep || 2,
      cwd = o.cwd || "~/lorx";
    let token = 0;
    const wait = (ms: number) => new Promise((r) => setTimeout(r, reduce ? 0 : ms));
    const fit = () => body.classList.toggle("over", body.scrollHeight > body.clientHeight + 2);
    const idle = () => {
      body.querySelector(".term-idle")?.remove();
      body.insertAdjacentHTML("beforeend", '<div class="term-idle"><span class="caret"></span></div>');
      fit();
    };
    const head = (sc: Scene) =>
      `<span class="tb-path">${tesc(sc.cwd || cwd)}</span>${sc.branch ? `<span class="tb-branch">${branchIco}${tesc(sc.branch)}</span>` : ""}`;
    async function run(sc: Scene, me: number) {
      body.querySelector(".term-idle")?.remove();
      const b = document.createElement("div");
      b.className = "tb running";
      b.innerHTML = `<div class="tb-head">${head(sc)}<span class="tb-status"><span class="spin"></span>running</span></div><div class="tb-cmd"><span class="t"></span><span class="caret"></span></div>`;
      body.append(b);
      [...body.querySelectorAll(".tb")].slice(0, -keep).forEach((x) => x.remove());
      const t = b.querySelector(".t")!;
      for (const ch of sc.cmd) {
        if (me !== token) return false;
        t.textContent += ch;
        await wait(34 + Math.random() * 30);
      }
      await wait(260);
      if (me !== token) return false;
      b.querySelector(".caret")!.remove();
      if (sc.lines?.length) {
        const out = document.createElement("div");
        out.className = "tb-out";
        b.append(out);
        for (const ln of sc.lines) {
          if (me !== token) return false;
          const tag = ln.i && ln.i.length > 2;
          out.insertAdjacentHTML(
            "beforeend",
            `<div class="tl ${ln.k || ""}"><span class="i${tag ? " tag" : ""}">${tesc(ln.i || "")}</span><span class="l">${tmd(ln.l || "")}</span><span class="r">${tesc(ln.r || "")}</span></div>`,
          );
          fit();
          await wait(ln.d || 170);
        }
      }
      const [k, txt] = sc.status || ["ok", "done"];
      const st = b.querySelector(".tb-status")!;
      st.className = "tb-status " + k;
      st.innerHTML = `${k === "ok" ? "✓" : k === "err" ? "✕" : "!"} ${tesc(txt)}${sc.dur ? ` <span class="tb-dur">${tesc(sc.dur)}</span>` : ""}`;
      b.classList.remove("running");
      return true;
    }
    return {
      async play(i: number) {
        const me = ++token;
        if (await run(o.scenes[i], me)) idle();
      },
      async queue(list: number[], gap = 900) {
        const me = ++token;
        for (const i of list) {
          if (!(await run(o.scenes[i], me))) return;
          await wait(gap);
        }
        idle();
      },
      render(list: number[]) {
        token++;
        body.innerHTML = "";
        list.forEach((i) => {
          const sc = o.scenes[i],
            k = (sc.status || ["ok"])[0];
          body.insertAdjacentHTML(
            "beforeend",
            `<div class="tb"><div class="tb-head">${head(sc)}<span class="tb-status ${k}">${k === "ok" ? "✓" : "!"} ${tesc((sc.status || [0, "done"])[1])}${sc.dur ? ` <span class="tb-dur">${tesc(sc.dur)}</span>` : ""}</span></div><div class="tb-cmd">${tesc(sc.cmd)}</div>${sc.lines?.length ? `<div class="tb-out">${sc.lines.map((ln) => `<div class="tl ${ln.k || ""}"><span class="i${ln.i && ln.i.length > 2 ? " tag" : ""}">${tesc(ln.i || "")}</span><span class="l">${tmd(ln.l || "")}</span><span class="r">${tesc(ln.r || "")}</span></div>`).join("")}</div>` : ""}</div>`,
          );
        });
        idle();
      },
    };
  },
};

/** Wires every shared behaviour on the current page. Listener cleanup is handled by the caller. */
export function initSite() {
  window.lorxToast = toast;
  window.lorxValidate = validate;
  window.LorxTerm = LorxTerm;

  document.addEventListener("input", (e) => {
    const t = e.target as Field;
    if (t.getAttribute?.("aria-invalid") === "true") validateField(t);
  });

  qsa<HTMLFormElement>("[data-newsletter]").forEach((f) =>
    f.addEventListener("submit", (e) => {
      e.preventDefault();
      const i = qs<HTMLInputElement>("input", f)!,
        m = f.nextElementSibling!;
      if (emailOk(i.value)) {
        m.textContent = `Thanks, product news will go to ${i.value.trim()}.`;
        i.value = "";
      } else {
        m.textContent = "Enter a valid email address.";
        i.focus();
      }
    }),
  );

  qsa<HTMLFormElement>("form[data-validate]").forEach((f) =>
    f.addEventListener("submit", (e) => {
      e.preventDefault();
      if (!validate(f)) return;
      const ok = f.dataset.success;
      if (ok) toast(ok);
      f.dispatchEvent(new CustomEvent("valid-submit"));
      if (f.dataset.reset !== undefined) f.reset();
    }),
  );

  /* accordions: single open */
  qsa("[data-accordion]").forEach((group) => {
    const items = qsa(":scope > *", group);
    items.forEach((item) =>
      qs("button", item)!.addEventListener("click", () => {
        const wasOpen = item.classList.contains("open");
        items.forEach((i) => {
          i.classList.remove("open");
          qs("button", i)!.setAttribute("aria-expanded", "false");
        });
        if (!wasOpen || group.dataset.accordion === "always") {
          item.classList.add("open");
          qs("button", item)!.setAttribute("aria-expanded", "true");
        }
      }),
    );
  });

  /* tabs: [data-tabs] buttons with aria-controls */
  qsa("[data-tabs]").forEach((list) => {
    const tabs = qsa('[role="tab"]', list);
    const select = (t: HTMLElement) =>
      tabs.forEach((x) => {
        const on = x === t;
        x.setAttribute("aria-selected", String(on));
        x.tabIndex = on ? 0 : -1;
        const p = document.getElementById(x.getAttribute("aria-controls") ?? "");
        if (p) p.hidden = !on;
      });
    tabs.forEach((t, i) => {
      t.addEventListener("click", () => select(t));
      t.addEventListener("keydown", (e) => {
        const d = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
        if (d) {
          const n = tabs[(i + d + tabs.length) % tabs.length];
          n.focus();
          select(n);
        }
      });
    });
  });

  /* inline handlers from the handoff, converted to data attributes by scripts/convert.mjs */
  qsa("[data-action='toggle-checked']").forEach((b) =>
    b.addEventListener("click", () => {
      const on = b.getAttribute("aria-checked") !== "true";
      b.setAttribute("aria-checked", String(on));
      toast((on ? b.dataset.toastOn : b.dataset.toastOff) ?? "");
    }),
  );
  qsa("[data-action='approve']").forEach((b) =>
    b.addEventListener("click", () => {
      const box = b.closest<HTMLElement>(".approve");
      if (box) box.dataset.state = "approved";
      toast(b.dataset.toast ?? "");
    }),
  );
  qsa("[data-toast]:not([data-action])").forEach((b) => b.addEventListener("click", () => toast(b.dataset.toast ?? "")));

  /* reveal on scroll */
  const io =
    "IntersectionObserver" in window
      ? new IntersectionObserver(
          (es) =>
            es.forEach((e) => {
              if (e.isIntersecting) {
                e.target.classList.add("in");
                io!.unobserve(e.target);
              }
            }),
          { rootMargin: "0px 0px -8% 0px" },
        )
      : null;
  qsa(".reveal").forEach((el) => (io ? io.observe(el) : el.classList.add("in")));

  /* showcase framing: ?shot hides scrollbars and shows reveal content; &anchor=<id>&y=<px> pins an element */
  const sp = new URLSearchParams(location.search);
  if (sp.has("shot")) {
    document.documentElement.classList.add("shot");
    qsa(".reveal").forEach((el) => el.classList.add("in"));
    const pin = () => {
      const el = sp.get("anchor") && document.getElementById(sp.get("anchor")!);
      if (el) window.scrollTo({ top: el.getBoundingClientRect().top + window.scrollY - Number(sp.get("y") || 0), behavior: "instant" });
    };
    (document.fonts ? document.fonts.ready : Promise.resolve()).then(pin);
  }

  return () => io?.disconnect();
}
