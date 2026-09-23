"use client";

import { useEffect } from "react";

type Registration = [EventTarget, string, EventListenerOrEventListenerObject, boolean | AddEventListenerOptions | undefined];
const disposers = new WeakMap<HTMLElement, () => void>();

/**
 * Runs the handoff's imperative behaviour against the server-rendered page.
 *
 * Every listener added during `init` is recorded so it can be removed when the page
 * really unmounts. React's development double-invoke unmounts while the DOM is
 * still attached; that pass is ignored so the page is wired exactly once.
 * `#main[data-behaviors="ready"]` marks a wired page (tests wait on it).
 */
export function useWiredPage(page: string, init: () => (() => void) | void) {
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
    let dispose: (() => void) | void;
    try {
      dispose = init();
    } catch (err) {
      console.error(`[lorx] behaviour for "${page}" failed`, err);
    } finally {
      EventTarget.prototype.addEventListener = add;
    }

    root.dataset.behaviors = "ready";
    disposers.set(root, () => {
      regs.forEach(([t, type, fn, opts]) => t.removeEventListener(type, fn, opts));
      dispose?.();
    });
    return teardown;
    // init is recreated each render; the page key is what identifies a wiring
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [page]);
}
