// App pages whose behaviour is wired to lorx-server: each runs this hand-written script instead
// of the design's prototype one (behaviors/pages/<page>.js, generated), on the same generated
// markup.
import type { PageTimers } from "@/lib/wire-page";
import device from "./device";

export const wiredInits: Record<string, (timers: PageTimers) => void> = { device };
