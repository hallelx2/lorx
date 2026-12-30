"use client";

import { useEffect } from "react";

export function CodeCopy() {
  useEffect(() => {
    const blocks = Array.from(document.querySelectorAll<HTMLElement>(".prose .doc-code"));
    const made: HTMLButtonElement[] = [];
    for (const block of blocks) {
      if (block.querySelector(".copy")) continue;
      const b = document.createElement("button");
      b.type = "button";
      b.className = "copy";
      b.textContent = "Copy";
      b.setAttribute("aria-label", "Copy this code");
      b.addEventListener("click", async () => {
        const text = block.querySelector("pre")?.innerText ?? "";
        try {
          await navigator.clipboard.writeText(text);
          b.textContent = "Copied";
          window.setTimeout(() => {
            b.textContent = "Copy";
          }, 1600);
        } catch {
          b.textContent = "Copy";
        }
      });
      block.appendChild(b);
      made.push(b);
    }
    return () => made.forEach((b) => b.remove());
  }, []);
  return null;
}
