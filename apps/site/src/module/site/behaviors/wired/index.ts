// Pages whose behaviour is wired to lorx-server. A page listed here runs this hand-written
// script instead of the design's prototype one (behaviors/pages/<page>.js, generated), on the
// same generated markup, so `bun run verify` still compares it with the design.
import type { PageTimers } from "@/lib/wire-page";
import register from "./register";

export const wiredInits: Record<string, (timers: PageTimers) => void> = { register };
