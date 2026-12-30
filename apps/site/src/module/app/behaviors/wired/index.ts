// Pages whose behaviour is wired to lorx-server by hand, on markup rendered on the server.
import type { PageTimers } from "@/lib/wire-page";
import device from "./device";
import repoNew from "./repo-new";

export const wiredInits: Record<string, (timers: PageTimers) => (() => void) | void> = { device, "repo-new": repoNew };
