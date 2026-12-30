"use client";

import { useEffect } from "react";

export function TocSpy() {
  useEffect(() => {
    const links = Array.from(document.querySelectorAll<HTMLAnchorElement>("[data-spy]"));
    const heads = Array.from(document.querySelectorAll<HTMLElement>(".dx-article h2[id], .prose h2[id]"));
    if (!heads.length) return;
    let current: string | null = null;
    const set = (id: string) => {
      if (id === current) return;
      current = id;
      links.forEach((a) => a.classList.toggle("on", a.getAttribute("data-spy") === id));
    };
    const pick = () => {
      let best = heads[0].id;
      for (const h of heads) if (h.getBoundingClientRect().top < 160) best = h.id;
      set(best);
    };
    const io = new IntersectionObserver(pick, { rootMargin: "0px 0px -55% 0px", threshold: [0, 1] });
    heads.forEach((h) => io.observe(h));
    window.addEventListener("scroll", pick, { passive: true });
    pick();
    return () => {
      io.disconnect();
      window.removeEventListener("scroll", pick);
    };
  }, []);
  return null;
}
