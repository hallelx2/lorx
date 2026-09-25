"use client";

import { useEffect } from "react";

/** "#L12" -> [12, 12]; "#L12-L20" -> [12, 20]; anything else -> null. */
function parse(hash: string): [number, number] | null {
  const m = hash.match(/^#L(\d+)(?:-L?(\d+))?$/);
  if (!m) return null;
  const a = +m[1],
    b = m[2] ? +m[2] : a;
  return [Math.min(a, b), Math.max(a, b)];
}

/**
 * Line links for a file view: #L12 highlights line 12 and #L12-L20 a range, on load and when
 * the hash changes. Clicking a line number selects it; shift-click extends the selection.
 * The rows are server-rendered <tr id="L{n}"> in `.code`.
 */
export function LineAnchors() {
  useEffect(() => {
    const table = document.querySelector<HTMLElement>("[data-lines]");
    if (!table) return;
    let anchor: number | null = parse(location.hash)?.[0] ?? null;
    const paint = (scroll: boolean) => {
      table.querySelectorAll("tr.hl").forEach((r) => r.classList.remove("hl"));
      const range = parse(location.hash);
      if (!range) return;
      for (let n = range[0]; n <= range[1]; n++) document.getElementById(`L${n}`)?.classList.add("hl");
      if (scroll) document.getElementById(`L${range[0]}`)?.scrollIntoView({ block: "center" });
    };
    const onClick = (e: MouseEvent) => {
      const a = (e.target as Element).closest<HTMLAnchorElement>("a[data-ln]");
      if (!a) return;
      e.preventDefault();
      const n = +a.dataset.ln!;
      const hash = e.shiftKey && anchor !== null && anchor !== n ? `#L${Math.min(anchor, n)}-L${Math.max(anchor, n)}` : `#L${n}`;
      if (!e.shiftKey) anchor = n;
      history.replaceState(history.state, "", hash);
      paint(false);
    };
    const onHash = () => paint(true);
    table.addEventListener("click", onClick);
    window.addEventListener("hashchange", onHash);
    paint(true);
    return () => {
      table.removeEventListener("click", onClick);
      window.removeEventListener("hashchange", onHash);
    };
  }, []);
  return null;
}
