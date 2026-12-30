"use client";

import { useEffect } from "react";

export function CodeCopy() {
  useEffect(() => {
    const blocks = Array.from(document.querySelectorAll<HTMLElement>(".dx-article .code, .prose .doc-code"));
    const made: HTMLButtonElement[] = [];
    for (const block of blocks) {
      const existing = block.querySelector<HTMLButtonElement>(".copy");
      const b = existing ?? document.createElement("button");
      if (!existing) {
        b.type = "button";
        b.className = "copy";
        b.textContent = "Copy";
        b.setAttribute("aria-label", "Copy this code");
        (block.querySelector(".code-top") ?? block).appendChild(b);
        made.push(b);
      }
      b.onclick = async () => {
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
      };
    }
    return () => made.forEach((b) => b.remove());
  }, []);
  return null;
}
