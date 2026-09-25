"use client";

// The theme choice on Settings → Account → Appearance. It applies at once and is kept in this
// browser under the same keys the app bar's theme button uses. Keeping it on the account
// (GET/PUT /user/preferences in docs/API.md) is not built on the server yet.

import { useEffect, useState } from "react";
import { toast } from "@/module/site/behaviors/site";

type Pref = "light" | "dark" | "system";

const read = (): Pref => {
  try {
    const v = localStorage.getItem("lorx-theme-pref");
    return v === "light" || v === "dark" ? v : "system";
  } catch {
    return "system";
  }
};

export function ThemeChoice() {
  const [pref, setPref] = useState<Pref>("system");
  useEffect(() => setPref(read()), []);

  const choose = (v: Pref) => {
    setPref(v);
    const t = v === "system" ? (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light") : v;
    document.documentElement.dataset.theme = t;
    try {
      // "system" leaves no theme stored, so the boot script (components/DesignHead.tsx) follows
      // prefers-color-scheme on every load instead of pinning today's answer.
      if (v === "system") localStorage.removeItem("lorx-theme");
      else localStorage.setItem("lorx-theme", t);
      localStorage.setItem("lorx-theme-pref", v);
    } catch {}
    toast(v === "system" ? "Following your system." : `Theme set to ${v}.`);
  };

  return (
    <div className="choice" data-theme-choice="" role="radiogroup" aria-label="Theme">
      {(
        [
          ["light", "sw-light", "Light"],
          ["dark", "sw-dark", "Dark"],
          ["system", "sw-sys", "Match my system"],
        ] as const
      ).map(([v, sw, label]) => (
        <label key={v}>
          <input type="radio" name="th" value={v} checked={pref === v} onChange={() => choose(v)} />
          <span className={`swatch ${sw}`}>
            <i></i>
            <i></i>
          </span>
          {label}
        </label>
      ))}
    </div>
  );
}
