import "server-only";

/**
 * Where git lives, for push instructions shown before any repository exists (a repository's own
 * page uses the `clone_urls` the API returns). LORX_GIT_ORIGIN when set (e.g.
 * https://git.lorx.space); otherwise the API's host with a leading `api.` swapped for `git.`, as
 * lorx.space is laid out; otherwise the API origin itself, which is how `lorx serve` serves git
 * on a single host.
 */
export function gitOrigin(): string {
  const set = process.env.LORX_GIT_ORIGIN?.trim();
  if (set && /^https?:\/\//.test(set)) return set.replace(/\/+$/, "");
  const api = (process.env.LORX_API_ORIGIN ?? process.env.NEXT_PUBLIC_LORX_API ?? "").replace(/\/+$/, "");
  try {
    const u = new URL(api);
    if (u.hostname.startsWith("api.")) u.hostname = `git.${u.hostname.slice(4)}`;
    return u.origin;
  } catch {
    return "";
  }
}
