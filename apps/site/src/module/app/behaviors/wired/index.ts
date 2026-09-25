// App pages whose behaviour is wired to lorx-server: each runs this hand-written script instead
// of the design's prototype one (behaviors/pages/<page>.js, generated), on markup that is either
// generated (device) or rendered on the server from the API (dashboard, profile, repo-new),
// or rendered by React on the API's data (settings-account: nothing imperative left to wire).
import type { PageTimers } from "@/lib/wire-page";
import dashboard from "./dashboard";
import device from "./device";
import profile from "./profile";
import repoNew from "./repo-new";

/** Settings → Account is React on the API's data (views/AccountSettingsView.tsx). */
const settingsAccount = () => {};

export const wiredInits: Record<string, (timers: PageTimers) => (() => void) | void> = { dashboard, device, profile, "repo-new": repoNew, "settings-account": settingsAccount };
