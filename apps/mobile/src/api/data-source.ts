// Which screens read the API and which still render the fixtures in src/mock. Screens move to
// the API one at a time; a screen's fixture file is deleted in the change that makes it live.

export type Screen = "home" | "inbox" | "search" | "profile" | "user" | "repo" | "list" | "code" | "cr" | "run" | "issue" | "agent";

/** Screens that are live on the API. A screen joins this list in the change that wires it. */
const LIVE: ReadonlySet<Screen> = new Set<Screen>([]);

/** Extra screens to switch on for local testing: EXPO_PUBLIC_LORX_API_SCREENS=repo,inbox */
// Typed explicitly: process.env's types come from Expo's generated (gitignored) files, which a
// fresh checkout does not have.
const screensFromEnv: string = process.env.EXPO_PUBLIC_LORX_API_SCREENS ?? "";
const FROM_ENV = new Set(
  screensFromEnv
    .split(",")
    .map((s: string) => s.trim())
    .filter(Boolean),
);

export function usesApi(screen: Screen): boolean {
  return LIVE.has(screen) || FROM_ENV.has(screen) || FROM_ENV.has("*");
}
