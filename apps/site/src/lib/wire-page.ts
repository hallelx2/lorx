"use client";

import { useEffect } from "react";

type Registration = [EventTarget, string, EventListenerOrEventListenerObject, boolean | AddEventListenerOptions | undefined];

/** Timer functions handed to a page script; everything they schedule is cancelled when the page unmounts. */
export type PageTimers = {
  setTimeout: (fn: TimerHandler, ms?: number, ...args: unknown[]) => number;
  setInterval: (fn: TimerHandler, ms?: number, ...args: unknown[]) => number;
  clearTimeout: (id?: number) => void;
  clearInterval: (id?: number) => void;
  requestAnimationFrame: (fn: FrameRequestCallback) => number;
  cancelAnimationFrame: (id: number) => void;
};

function trackedTimers() {
  const timeouts = new Set<number>(),
    intervals = new Set<number>(),
    frames = new Set<number>();
  const timers: PageTimers = {
    setTimeout: (fn: TimerHandler, ms?: number, ...args: unknown[]) => {
      const id = window.setTimeout(
        (...a: unknown[]) => {
          timeouts.delete(id);
          if (typeof fn === "function") fn(...a);
        },
        ms,
        ...args,
      );
      timeouts.add(id);
      return id;
    },
    setInterval: (fn: TimerHandler, ms?: number, ...args: unknown[]) => {
      const id = window.setInterval(fn, ms, ...args);
      intervals.add(id);
      return id;
    },
    clearTimeout: (id?: number) => {
      if (id !== undefined) timeouts.delete(id);
      window.clearTimeout(id);
    },
    clearInterval: (id?: number) => {
      if (id !== undefined) intervals.delete(id);
      window.clearInterval(id);
    },
    requestAnimationFrame: (fn: FrameRequestCallback) => {
      const id = window.requestAnimationFrame((t) => {
        frames.delete(id);
        fn(t);
      });
      frames.add(id);
      return id;
    },
    cancelAnimationFrame: (id: number) => {
      frames.delete(id);
      window.cancelAnimationFrame(id);
    },
  };
  const clearAll = () => {
    timeouts.forEach((id) => window.clearTimeout(id));
    intervals.forEach((id) => window.clearInterval(id));
    frames.forEach((id) => window.cancelAnimationFrame(id));
  };
  return { timers, clearAll };
}
const disposers = new WeakMap<HTMLElement, () => void>();

/**
 * Runs the handoff's imperative behaviour against the server-rendered page.
 *
 * Every listener added during `init`, and every timer the page schedules through the
 * timers it is handed, is recorded so it can be removed when the page
 * really unmounts. React's development double-invoke unmounts while the DOM is
 * still attached; that pass is ignored so the page is wired exactly once.
 * `#main[data-behaviors="ready"]` marks a wired page (tests wait on it).
 */
export function useWiredPage(page: string, init: (timers: PageTimers) => (() => void) | void) {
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
    const { timers, clearAll } = trackedTimers();
    let dispose: (() => void) | void;
    try {
      dispose = init(timers);
    } catch (err) {
      console.error(`[lorx] behaviour for "${page}" failed`, err);
    } finally {
      EventTarget.prototype.addEventListener = add;
    }

    root.dataset.behaviors = "ready";
    disposers.set(root, () => {
      regs.forEach(([t, type, fn, opts]) => t.removeEventListener(type, fn, opts));
      clearAll();
      dispose?.();
    });
    return teardown;
    // init is recreated each render; the page key is what identifies a wiring
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [page]);
}
