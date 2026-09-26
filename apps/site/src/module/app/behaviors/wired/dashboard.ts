// The live dashboard (views/LiveDashboardView.tsx): the greeting by the visitor's own clock,
// finding a repository in the rail, "Show all", and the activity tabs. The rows themselves are
// rendered on the server from the API.
import type { PageTimers } from "@/lib/wire-page";

/** Mirrors RAIL_ROWS in views/LiveDashboardView.tsx. */
const RAIL_ROWS = 7;

export default function init(_timers: PageTimers) {
  const { $, $$ } = window.LorxApp;

  const greet = $<HTMLElement>("[data-greet]");
  if (greet?.dataset.name) {
    const h = new Date().getHours();
    greet.textContent = `${h < 12 ? "Good morning" : h < 18 ? "Good afternoon" : "Good evening"}, ${greet.dataset.name}`;
  }

  // The rails scroll with the page and pin once their end is on screen (as the design does).
  const railRO = new ResizeObserver((es) => es.forEach((e) => (e.target as HTMLElement).style.setProperty("--rail-h", `${(e.target as HTMLElement).offsetHeight}px`)));
  $$<HTMLElement>(".rail").forEach((r) => railRO.observe(r));

  const input = $<HTMLInputElement>("#rf");
  const rows = $$<HTMLAnchorElement>("[data-repos] .repo");
  const none = $<HTMLElement>("[data-no-repos]");
  const all = $<HTMLButtonElement>("[data-show-all]");
  let showAll = false;
  const render = () => {
    const q = input?.value.trim().toLowerCase() ?? "";
    let shown = 0,
      matched = 0;
    rows.forEach((r) => {
      const hit = (r.dataset.name ?? "").includes(q);
      if (hit) matched++;
      const visible = hit && (!!q || showAll || shown < RAIL_ROWS);
      if (visible) shown++;
      r.hidden = !visible;
    });
    if (none && rows.length) none.style.display = matched ? "none" : "block";
    if (all) {
      all.hidden = !!q;
      all.textContent = showAll ? "Show fewer" : `Show all ${rows.length}`;
    }
  };
  input?.addEventListener("input", render);
  all?.addEventListener("click", () => {
    showAll = !showAll;
    render();
  });

  const tabs = $$<HTMLButtonElement>("[data-feed-tabs] [role='tab']");
  // Everything in the feed that belongs to a tab: push events, and the activity list.
  const events = $$<HTMLElement>("[data-feed] > [data-f]");
  const empties = $$<HTMLElement>("[data-feed-empty]");
  tabs.forEach((t) =>
    t.addEventListener("click", () => {
      const f = t.dataset.f!;
      tabs.forEach((x) => x.setAttribute("aria-selected", String(x === t)));
      let n = 0;
      events.forEach((ev) => {
        ev.hidden = ev.dataset.f !== f;
        if (!ev.hidden) n++;
      });
      empties.forEach((p) => (p.style.display = p.dataset.for === f && !n ? "block" : "none"));
    }),
  );

  return () => railRO.disconnect();
}
