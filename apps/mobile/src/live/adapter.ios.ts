// iOS: an ActivityKit Live Activity through expo-widgets (src/live/CiRunActivity.tsx).
import { after, type LiveActivity } from "expo-widgets";
import CiRunActivity from "./CiRunActivity";
import type { LiveAdapter, RunActivity } from "./types";

let current: LiveActivity<RunActivity> | null = null;

/** The one ci #319 activity: this process's, or one that outlived the last launch. */
function instance() {
  if (!current) current = CiRunActivity.getInstances()[0] ?? null;
  return current;
}

export const adapter: LiveAdapter = {
  // Live Activities need no runtime permission; the user can switch them off in Settings
  prepare: async () => true,
  show(a) {
    const live = instance();
    if (live) live.update(a).catch(() => {});
    else {
      try {
        current = CiRunActivity.start(a, "lorx://run");
      } catch {
        current = null; // disabled in Settings, or unsupported (iPad before 17, iOS before 16.2)
      }
    }
  },
  finish(a, lingerMs) {
    const live = instance();
    if (!live) return;
    live.end(after(new Date(Date.now() + lingerMs)), a, new Date()).catch(() => {});
    current = null;
  },
  clear() {
    const live = instance();
    if (!live) return;
    live.end("immediate").catch(() => {});
    current = null;
  },
};
