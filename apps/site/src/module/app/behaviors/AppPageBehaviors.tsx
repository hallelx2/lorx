"use client";

import { useRouter } from "next/navigation";
import { useWiredPage } from "@/lib/wire-page";
import { initSite } from "@/module/site/behaviors/site";
import { initApp } from "./app";
import { pageInits } from "./pages";
import { wiredInits } from "./wired";

type Props = {
  page: string;
  /** The design's <body data-*> attributes for this page; page scripts read some of them. */
  body?: Record<string, string>;
};

/** Wires lorx.js and app.js behaviour, then the page's own script, as the design loads them. */
export function AppPageBehaviors({ page, body = {} }: Props) {
  const router = useRouter();
  useWiredPage(page, (timers) => {
    const set = Object.entries(body);
    set.forEach(([k, v]) => (document.body.dataset[k] = v));
    const disposeSite = initSite();
    initApp((href) => router.push(href));
    const disposePage = (wiredInits[page] ?? pageInits[page])?.(timers);
    return () => {
      if (typeof disposePage === "function") disposePage();
      disposeSite();
      set.forEach(([k]) => delete document.body.dataset[k]);
    };
  });
  return null;
}
