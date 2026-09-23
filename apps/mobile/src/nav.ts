import { useRouter, type Href } from "expo-router";
import { tap } from "@/ui/kit";

const TAB_ROUTES: Record<string, string> = { home: "/", inbox: "/inbox", search: "/search", profile: "/profile" };

/** Maps a design link ("cr.html", "issue.html?id=LX-131", "run.html?fail") to an app route. */
export function toRoute(href: string): Href {
  const [path, query] = href.split("?");
  const name = path.replace(/\.html$/, "");
  // someone else's profile is pushed on the stack; yours is the You tab
  if (name === "profile" && query && /(^|&)u=/.test(query)) return `/user?${query}` as Href;
  const base = TAB_ROUTES[name] ?? `/${name}`;
  return (query ? `${base}?${query}` : base) as Href;
}

/** Push a design link, with the design's light haptic on navigation. */
export function useGo() {
  const router = useRouter();
  return (href: string) => {
    tap();
    router.push(toRoute(href));
  };
}
