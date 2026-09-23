// Android: an ongoing progress notification, promoted to a Live Update on Android 16 (modules/lorx-live).
import { LorxLive } from "../../modules/lorx-live";
import { light } from "@/theme/tokens.generated";
import type { LiveAdapter, RunActivity } from "./types";

const KEY = "ci-319";

const state = (a: RunActivity, extra: { timeoutMs?: number } = {}) => ({
  key: KEY,
  title: a.headline,
  text: a.label,
  sub: a.where,
  chip: a.chip,
  progress: a.pct / 100,
  segments: a.jobs.length,
  done: a.done,
  startedAt: a.startedAt,
  url: "lorx://run",
  action: "Open run",
  accent: light.accent,
  ...extra,
});

export const adapter: LiveAdapter = {
  async prepare() {
    if (!LorxLive) return false;
    const now = await LorxLive.getPermissionAsync();
    if (now.granted) return true;
    if (!now.canAskAgain && now.status === "denied") return false;
    return (await LorxLive.requestPermissionAsync()).granted;
  },
  show: (a) => void LorxLive?.show(state(a)),
  finish: (a, lingerMs) => void LorxLive?.show(state(a, { timeoutMs: lingerMs })),
  clear: () => LorxLive?.dismiss(KEY),
};
