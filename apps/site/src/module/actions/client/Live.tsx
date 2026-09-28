"use client";
// Small client leaves for the Actions pages.
import { useRouter } from "next/navigation";
import { useEffect, useLayoutEffect, useRef, useState } from "react";

/**
 * Re-renders the page on the server every few seconds while something on it is still queued or
 * running, so statuses, timings and new runs appear without a reload. Slower in a hidden tab;
 * stops once everything shown has finished. Run events are not on the event stream yet
 * (HAL-1613), so this polls; it becomes a LiveRefresh subscription when they are.
 */
export function PollWhileActive({ active, every = 3000 }: { active: boolean; every?: number }) {
  const router = useRouter();
  useEffect(() => {
    if (!active) return;
    let timer: number | undefined;
    const tick = () => {
      router.refresh();
      timer = window.setTimeout(tick, document.visibilityState === "visible" ? every : every * 5);
    };
    timer = window.setTimeout(tick, every);
    const onVisible = () => {
      if (document.visibilityState === "visible") {
        window.clearTimeout(timer);
        tick();
      }
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [active, every, router]);
  return null;
}

/**
 * Draws the lines between jobs in the graph (the design's `svg.wires`): from each job it needs
 * to the job, measured after layout and again on resize. Jobs carry `data-job` and a
 * space-separated `data-needs`; the selected job's lines are highlighted.
 */
export function GraphWires({ selected }: { selected?: string }) {
  const svg = useRef<SVGSVGElement>(null);
  const [tick, setTick] = useState(0);
  useEffect(() => {
    const on = () => setTick((t) => t + 1);
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);
  useLayoutEffect(() => {
    const el = svg.current;
    const root = el?.parentElement;
    if (!el || !root) return;
    const base = root.getBoundingClientRect();
    const byKey = new Map<string, Element>();
    root.querySelectorAll<HTMLElement>("[data-job]").forEach((j) => byKey.set(j.dataset.job ?? "", j));
    const paths: string[] = [];
    byKey.forEach((to, key) => {
      const needs = ((to as HTMLElement).dataset.needs ?? "").split(" ").filter(Boolean);
      for (const n of needs) {
        const from = byKey.get(n);
        if (!from) continue;
        const a = from.getBoundingClientRect();
        const b = to.getBoundingClientRect();
        const x1 = a.right - base.left;
        const y1 = a.top + a.height / 2 - base.top;
        const x2 = b.left - base.left;
        const y2 = b.top + b.height / 2 - base.top;
        const mx = (x1 + x2) / 2;
        const hot = selected && (selected === key || selected === n) ? ' class="hot"' : "";
        paths.push(`<path d="M${x1} ${y1} C${mx} ${y1} ${mx} ${y2} ${x2} ${y2}"${hot}/>`);
      }
    });
    el.innerHTML = paths.join("");
  });
  return <svg ref={svg} className="wires" aria-hidden="true" data-tick={tick} />;
}

/** Filters the rows on the page by what they say (number, branch, commit, actor, workflow). */
export function RowFilter({ placeholder }: { placeholder: string }) {
  const [q, setQ] = useState("");
  useEffect(() => {
    const needle = q.trim().toLowerCase();
    const rows = document.querySelectorAll<HTMLElement>("[data-run-row]");
    let shown = 0;
    rows.forEach((r) => {
      const hit = !needle || (r.dataset.text ?? "").includes(needle);
      r.hidden = !hit;
      if (hit) shown++;
    });
    const none = document.querySelector<HTMLElement>("[data-no-match]");
    if (none) none.hidden = shown > 0 || rows.length === 0;
  }, [q]);
  return (
    <div className="search">
      <svg>
        <use href="#i-search" />
      </svg>
      <input value={q} onChange={(e) => setQ(e.target.value)} placeholder={placeholder} aria-label="Filter runs" />
    </div>
  );
}
