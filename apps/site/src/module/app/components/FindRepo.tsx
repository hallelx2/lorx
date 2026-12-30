"use client";
// Narrows the repository cards on the page as you type.
import { useEffect, useState } from "react";
import { Ico } from "./Ico";

export function FindRepo() {
  const [q, setQ] = useState("");
  useEffect(() => {
    const needle = q.trim().toLowerCase();
    let shown = 0;
    document.querySelectorAll<HTMLElement>(".rgrid [data-name]").forEach((c) => {
      c.hidden = !!needle && !c.dataset.name!.includes(needle);
      if (!c.hidden) shown++;
    });
    const none = document.querySelector<HTMLElement>("[data-no-repos]");
    if (none) none.hidden = !needle || shown > 0;
  }, [q]);
  return (
    <label className="search" style={{ width: 240, margin: 0 }}>
      <Ico n="search" />
      <input type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Find a repository" aria-label="Find a repository" />
    </label>
  );
}
