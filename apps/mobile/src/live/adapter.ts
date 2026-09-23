// Web and anything else: the in-app surfaces carry the run; there is no system Live Activity.
import type { LiveAdapter } from "./types";

export const adapter: LiveAdapter = {
  prepare: async () => false,
  show: () => {},
  finish: () => {},
  clear: () => {},
};
