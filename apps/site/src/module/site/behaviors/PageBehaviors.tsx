"use client";

import { useWiredPage } from "@/lib/wire-page";
import { initSite } from "./site";
import { pageInits } from "./pages";
import { wiredInits } from "./wired";

/** Wires the marketing site's shared behaviour and the page's own script (wired to the API when it is). */
export function PageBehaviors({ page }: { page: string }) {
  useWiredPage(page, (timers) => {
    const disposeSite = initSite();
    (wiredInits[page] ?? pageInits[page])?.(timers);
    return disposeSite;
  });
  return null;
}
