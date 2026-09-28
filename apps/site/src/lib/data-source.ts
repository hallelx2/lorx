// Which screens read the API and which still render the design's mock data. Screens move to
// the API one at a time, as lorx-server grows the endpoints they need (docs/API.md), so
// `bun run verify` can prove each swap changed nothing on screen before the next one starts.
import type { ROUTES } from "@/module/app/routes";

/** A screen, named by its design page (the keys of ROUTES: "dashboard", "repo", …). */
export type Screen = keyof typeof ROUTES & string;

/** Screens that are live on the API. A screen joins this list in the change that wires it. */
const LIVE: ReadonlySet<Screen> = new Set<Screen>([
  "dashboard",
  "profile",
  "repo-new",
  // The repository browser (src/app/(app)/[owner]/[repo]): home, tree, file, blame, history,
  // commit, branches (HAL-1446, HAL-1447).
  "repo",
  // /{owner}/{repo}/compare/{base}...{head}, which opens change requests.
  "compare",
  // HAL-1448 / HAL-1543: /{owner}/{repo}/crs, /crs/new, /cr/{n} and /cr/{n}/conflicts. The flat
  // design routes redirect: the API has no cross-repository change request list yet.
  "change-requests",
  "change-request",
  // HAL-1449: Settings → Account (tokens, SSH keys, sign-in methods, security log).
  "settings-account",
  // HAL-1612: Settings → Runners, the account's runners (and /{owner}/{repo}/settings/runners).
  "settings-runners",
  // HAL-1727: /{owner}/{repo}/actions, /actions/runs/{n} and /actions/workflows. The flat /actions
  // lists each repository's latest run; /run and /workflows redirect to it.
  "actions",
  "run",
  "workflows",
]);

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
