"use client";

import { useEffect } from "react";
import { benchMarkSrc } from "./BenchMark";

const BENCH: Record<string, { lang: string; cold: [string, number][]; warm: [string, number][] }> = {
  ripgrep: {
    lang: "Rust",
    cold: [["Lorx", 132.2], ["act", 135.2], ["Forgejo Actions", 154.0], ["GitLab Runner", 193.0]],
    warm: [["Lorx", 38.8], ["act", 133.3], ["Forgejo Actions", 155.9], ["GitLab Runner", 104.7]],
  },
  express: {
    lang: "JavaScript",
    cold: [["Lorx", 55.1], ["act", 50.4], ["Forgejo Actions", 62.0], ["GitLab Runner", 63.0]],
    warm: [["Lorx", 37.5], ["act", 43.4], ["Forgejo Actions", 57.6], ["GitLab Runner", 58.5]],
  },
  flask: {
    lang: "Python",
    cold: [["Lorx", 33.9], ["act", 38.4], ["Forgejo Actions", 52.1], ["GitLab Runner", 50.7]],
    warm: [["Lorx", 33.0], ["act", 38.2], ["Forgejo Actions", 50.8], ["GitLab Runner", 49.7]],
  },
  cobra: {
    lang: "Go",
    cold: [["Lorx", 47.7], ["act", 42.6], ["Forgejo Actions", 55.9], ["GitLab Runner", 55.2]],
    warm: [["Lorx", 2.9], ["act", 30.1], ["Forgejo Actions", 41.6], ["GitLab Runner", 20.4]],
  },
};

export function PublicBehaviors({ bodyClass = "" }: { bodyClass?: string }) {
  useEffect(() => {
    const prev = document.body.className;
    document.body.className = bodyClass;
    document.body.id = "top";

    const onCopy = async (event: MouseEvent) => {
      const button = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-copy]");
      if (!button) return;
      const node = document.querySelector(button.getAttribute("data-copy") || "");
      if (!node) return;
      const text = node.textContent?.trim() ?? "";
      const label = button.textContent;
      try {
        await navigator.clipboard.writeText(text);
        button.textContent = "Copied";
        window.setTimeout(() => {
          button.textContent = label;
        }, 1600);
      } catch {
        button.textContent = label;
      }
    };
    document.addEventListener("click", onCopy);

    // Home benchmark folder
    let repo = "ripgrep";
    let mode: "cold" | "warm" = "warm";
    const paint = () => {
      const data = BENCH[repo];
      const rows = data[mode];
      const max = Math.max(...rows.map((r) => r[1]));
      const list = document.getElementById("bench-rows");
      const meta = document.getElementById("bench-meta");
      const live = document.getElementById("bench-live");
      if (meta) meta.textContent = `${repo} · ${data.lang} · ${mode === "cold" ? "Cold" : "Warm"} · pipeline`;
      if (live) live.textContent = `${repo}, ${data.lang}, ${mode}, pipeline.`;
      if (list) {
        list.innerHTML = rows
          .map(([name, value]) => {
            const width = ((value / max) * 100).toFixed(1);
            const lorx = name === "Lorx" ? " is-lorx" : "";
            const src = benchMarkSrc(name);
            const mark = src ? `<img class="bm-logo" src="${src}" alt="" width="16" height="16">` : "";
            return `<li class="bar-row"><span class="bar-name">${mark}${name}</span><span class="bar-track"><span class="bar-fill${lorx}" style="width:${width}%"></span></span><span class="bar-val">${value.toFixed(1)}s</span></li>`;
          })
          .join("");
      }
    };
    const onTab = (event: Event) => {
      const t = event.target as HTMLElement;
      const folder = t.closest<HTMLButtonElement>(".folder-tab");
      const modeTab = t.closest<HTMLButtonElement>(".mode-tab");
      if (folder?.dataset.repo) {
        repo = folder.dataset.repo;
        document.querySelectorAll(".folder-tab").forEach((b) => {
          const on = b === folder;
          b.setAttribute("aria-selected", on ? "true" : "false");
          (b as HTMLButtonElement).tabIndex = on ? 0 : -1;
        });
        paint();
      }
      if (modeTab?.dataset.mode === "cold" || modeTab?.dataset.mode === "warm") {
        mode = modeTab.dataset.mode;
        document.querySelectorAll(".mode-tab").forEach((b) => {
          const on = b === modeTab;
          b.setAttribute("aria-selected", on ? "true" : "false");
          (b as HTMLButtonElement).tabIndex = on ? 0 : -1;
        });
        paint();
      }
    };
    document.addEventListener("click", onTab);

    // Dashboard lift
    const scene = document.querySelector<HTMLElement>(".hero5 .scene");
    const tilt = scene?.querySelector<HTMLElement>(".tilt");
    const dash = tilt?.querySelector<HTMLElement>(".dash");
    const cleanups: Array<() => void> = [];
    if (dash && tilt && scene) {
      dash.querySelectorAll(".dash-chrome, .dash-col, .run, .step").forEach((el) => {
        el.classList.add("lift");
        el.setAttribute("tabindex", "0");
      });
      const svg = dash.querySelector(".graph-pane svg");
      if (svg && !svg.querySelector(".gnode")) {
        const kids = Array.from(svg.children);
        let group: SVGGElement | null = null;
        for (const k of kids) {
          if (k.tagName === "rect") {
            group = document.createElementNS("http://www.w3.org/2000/svg", "g");
            group.setAttribute("class", "gnode");
            group.setAttribute("tabindex", "0");
            svg.insertBefore(group, k);
          }
          if (group && (k.tagName === "rect" || k.tagName === "text")) group.appendChild(k);
        }
      }
      const pick = Array.from(dash.querySelectorAll<HTMLElement>(".dash-chrome, .run, .step, .gnode"));
      const setLift = (t: Element | null) => {
        dash.querySelectorAll(".hov").forEach((x) => {
          if (x !== t) x.classList.remove("hov");
        });
        t?.classList.add("hov");
      };
      const hit = (e: PointerEvent | MouseEvent, extra: HTMLElement[] = []) => {
        let t: HTMLElement | null = null;
        for (const el of [...pick, ...extra]) {
          const r = el.getBoundingClientRect();
          if (e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom) {
            if (!t || el.classList.contains("run") || el.classList.contains("step") || el.classList.contains("gnode")) t = el;
          }
        }
        return t;
      };
      const move = (e: PointerEvent) => {
        if (e.pointerType === "touch") return;
        setLift(hit(e));
      };
      const leave = () => setLift(null);
      const click = (e: MouseEvent) => {
        const coarse = matchMedia("(hover: none)").matches || matchMedia("(pointer: coarse)").matches;
        if (!coarse && (e as PointerEvent).pointerType !== "touch") return;
        const t = hit(e, Array.from(dash.querySelectorAll<HTMLElement>(".dash-col")));
        if (!t) return;
        const on = t.classList.contains("is-lift");
        dash.querySelectorAll(".is-lift").forEach((x) => x.classList.remove("is-lift"));
        if (!on) t.classList.add("is-lift");
      };
      const key = (e: KeyboardEvent) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        const t = (e.target as HTMLElement).closest(".lift, .gnode");
        if (!t) return;
        e.preventDefault();
        t.classList.toggle("is-lift");
      };
      dash.addEventListener("pointermove", move);
      dash.addEventListener("pointerleave", leave);
      dash.addEventListener("click", click);
      dash.addEventListener("keydown", key);
      cleanups.push(() => {
        dash.removeEventListener("pointermove", move);
        dash.removeEventListener("pointerleave", leave);
        dash.removeEventListener("click", click);
        dash.removeEventListener("keydown", key);
      });
      const reduce = matchMedia("(prefers-reduced-motion: reduce)");
      const coarse = matchMedia("(hover: none)");
      if (!reduce.matches && !coarse.matches) {
        let raf = 0;
        let tx = 0;
        let ty = 0;
        const sceneMove = (e: PointerEvent) => {
          const r = scene.getBoundingClientRect();
          ty = ((e.clientX - r.left) / r.width - 0.5) * 8;
          tx = -((e.clientY - r.top) / r.height - 0.5) * 6;
          if (!raf)
            raf = requestAnimationFrame(() => {
              raf = 0;
              tilt.style.setProperty("--px", tx.toFixed(2));
              tilt.style.setProperty("--py", ty.toFixed(2));
            });
        };
        const sceneLeave = () => {
          tilt.style.setProperty("--px", "0");
          tilt.style.setProperty("--py", "0");
        };
        scene.addEventListener("pointermove", sceneMove);
        scene.addEventListener("pointerleave", sceneLeave);
        cleanups.push(() => {
          scene.removeEventListener("pointermove", sceneMove);
          scene.removeEventListener("pointerleave", sceneLeave);
        });
      }
    }

    return () => {
      document.removeEventListener("click", onCopy);
      document.removeEventListener("click", onTab);
      cleanups.forEach((fn) => fn());
      document.body.className = prev;
    };
  }, [bodyClass]);

  return null;
}
