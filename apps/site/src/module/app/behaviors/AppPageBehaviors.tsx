"use client";

import { useRouter } from "next/navigation";
import { useWiredPage } from "@/lib/wire-page";
import { initApp } from "./app";
import { wiredInits } from "./wired";

/** Wires the shared behaviours on this page's markup, then the page's own, if it has any. */
export function AppPageBehaviors({ page }: { page: string }) {
  const router = useRouter();
  useWiredPage(page, (timers) => {
    initApp((href) => router.push(href));
    return wiredInits[page]?.(timers);
  });
  return null;
}
