// iOS: an ActivityKit Live Activity through expo-widgets (src/live/CiRunActivity.tsx).
import { after, type LiveActivity } from "expo-widgets";
import CiRunActivity from "./CiRunActivity";
import type { LiveAdapter, RunActivity } from "./types";

let current: LiveActivity<RunActivity> | null = null;
/** Activities we ended. An ended one stays in getInstances() while it lingers on screen,
 *  and updates to it are ignored, so a quick re-run must not adopt it. */
const ended = new Set<string>();

/** The one live ci #319 activity: this process's, or one that outlived the last launch. */
function instance() {
  if (!current) current = CiRunActivity.getInstances().find((a) => !ended.has(a.getId())) ?? null;
  return current;
}
function endCurrent(live: LiveActivity<RunActivity>) {
  ended.add(live.getId());
  current = null;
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
    endCurrent(live);
    live.end(after(new Date(Date.now() + lingerMs)), a, new Date()).catch(() => {});
  },
  clear() {
    const live = instance();
    if (!live) return;
    endCurrent(live);
    live.end("immediate").catch(() => {});
  },
};
