"use client";
// Filters the rows of a runs ledger as you type.
import { useEffect, useState } from "react";
import { Ico } from "@/module/app/components/Ico";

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
    <label className="search rowf">
      <Ico n="search" />
      <input type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder={placeholder} aria-label="Filter runs" />
    </label>
  );
}
