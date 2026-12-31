"use client";
// A menu that becomes a sideways-scrolling strip on a phone. It opens with the current page's
// entry in view: without this, the last entries start cut off at the edge.
import { useEffect, useRef } from "react";

export function ScrollNav({ current, children, ...nav }: { current: string; children: React.ReactNode } & React.ComponentProps<"nav">) {
  const ref = useRef<HTMLElement>(null);
  useEffect(() => {
    const el = ref.current;
    const on = el?.querySelector("[aria-current='page']");
    if (!el || !on) return;
    // Only this strip moves: scrollIntoView would scroll the page as well.
    const [strip, tab] = [el.getBoundingClientRect(), on.getBoundingClientRect()];
    el.scrollLeft += tab.left - strip.left - (strip.width - tab.width) / 2;
  }, [current]);
  return (
    <nav ref={ref} {...nav}>
      {children}
    </nav>
  );
}
