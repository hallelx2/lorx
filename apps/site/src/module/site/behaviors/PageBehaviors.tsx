"use client";

import { useWiredPage } from "@/lib/wire-page";
import { initSite } from "./site";
import { pageInits } from "./pages";

/** Wires the marketing site's shared behaviour and the page's own script. */
export function PageBehaviors({ page }: { page: string }) {
  useWiredPage(page, (timers) => {
    const disposeSite = initSite();
    pageInits[page]?.(timers);
    return disposeSite;
  });
  return null;
}
