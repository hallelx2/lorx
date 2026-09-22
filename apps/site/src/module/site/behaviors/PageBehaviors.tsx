"use client";

import { useEffect } from "react";
import { initSite } from "./site";
import { pageInits } from "./pages";

const disposers = new WeakMap<HTMLElement, () => void>();

type Registration = [EventTarget, string, EventListenerOrEventListenerObject, boolean | AddEventListenerOptions | undefined];

/**
 * Runs the handoff's behaviour against the server-rendered page.
 *
 * Every listener added during init is recorded so it can be removed when the page
 * really unmounts. React's development double-invoke unmounts while the DOM is
 * still attached; that pass is ignored so the page is wired exactly once.
 */
export function PageBehaviors({ page }: { page: string }) {
  useEffect(() => {
    const root = document.getElementById("main");
    if (!root) return;
    const teardown = () => {
      if (root.isConnected) return;
      disposers.get(root)?.();
      disposers.delete(root);
    };
    if (disposers.has(root)) return teardown;

    const regs: Registration[] = [];
    const add = EventTarget.prototype.addEventListener;
    EventTarget.prototype.addEventListener = function (this: EventTarget | undefined, type, fn, opts) {
      // A bare addEventListener(...) in a page script targets window but arrives with no `this`.
      const target = this ?? window;
      if (fn) regs.push([target, type, fn, opts]);
      return add.call(target, type, fn, opts);
    };
    let disposeSite: (() => void) | undefined;
    try {
      disposeSite = initSite();
      pageInits[page]?.();
    } catch (err) {
      console.error(`[lorx-site] behaviour for "${page}" failed`, err);
    } finally {
      EventTarget.prototype.addEventListener = add;
    }

    root.dataset.behaviors = "ready"; // tests wait on this
    disposers.set(root, () => {
      regs.forEach(([t, type, fn, opts]) => t.removeEventListener(type, fn, opts));
      disposeSite?.();
    });
    return teardown;
  }, [page]);

  return null;
}
