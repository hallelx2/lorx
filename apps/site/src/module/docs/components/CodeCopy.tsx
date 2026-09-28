"use client";

// A copy button on every code block of a docs page. The page is rendered on the server; this
// only adds the buttons once it is in the browser.
import { useEffect } from "react";
import { toast } from "@/module/site/behaviors/site";

export function CodeCopy() {
  useEffect(() => {
    const blocks = Array.from(document.querySelectorAll<HTMLElement>(".prose .doc-code"));
    const made: HTMLButtonElement[] = [];
    for (const block of blocks) {
      if (block.querySelector(".copy")) continue;
      const b = document.createElement("button");
      b.type = "button";
      b.className = "btn btn-sm btn-ghost copy";
      b.textContent = "Copy";
      b.setAttribute("aria-label", "Copy this code");
      b.addEventListener("click", async () => {
        const text = block.querySelector("pre")?.innerText ?? "";
        try {
          await navigator.clipboard.writeText(text);
          toast("Copied.");
        } catch {
          toast("Couldn't copy: select the text and copy it instead.");
        }
      });
      block.appendChild(b);
      made.push(b);
    }
    return () => made.forEach((b) => b.remove());
  }, []);
  return null;
}
