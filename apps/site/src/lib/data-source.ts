// Which screens read the API and which still render the design's mock data. Screens move to
// the API one at a time, as lorx-server grows the endpoints they need (docs/API.md), so
// `bun run verify` can prove each swap changed nothing on screen before the next one starts.
import type { ROUTES } from "@/module/app/routes";

/** A screen, named by its design page (the keys of ROUTES: "dashboard", "repo", …). */
export type Screen = keyof typeof ROUTES & string;

/** Screens that are live on the API. A screen joins this list in the change that wires it. */
const LIVE: ReadonlySet<Screen> = new Set<Screen>(["dashboard", "profile", "repo-new"]);

/** Extra screens to switch on for local testing: NEXT_PUBLIC_LORX_API_SCREENS=repo,inbox */
const screensFromEnv: string = process.env.NEXT_PUBLIC_LORX_API_SCREENS ?? "";
const FROM_ENV = new Set(
  screensFromEnv
    .split(",")
    .map((s: string) => s.trim())
    .filter(Boolean),
);

export function usesApi(screen: Screen): boolean {
  return LIVE.has(screen) || FROM_ENV.has(screen) || FROM_ENV.has("*");
}
