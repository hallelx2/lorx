/**
 * Public pages share one layout, and that layout does not reload stylesheets on
 * client navigation. Load every public sheet so a later page is not left with
 * the previous page's CSS.
 */
export function sheetsFor(_pathname: string): string[] {
  return ["site", "v5", "v6", "v7-ill", "v7-pages", "v8-hero", "v8-bench", "v8-docs", "auth", "fixes"];
}

export function bodyClassFor(pathname: string): string {
  if (pathname === "/benchmarks") return "v7 v8b";
  if (pathname === "/product" || pathname === "/bit" || pathname === "/runners" || pathname === "/integrations") return "v7";
  if (pathname === "/docs") return "v8d v8d-home";
  if (pathname.startsWith("/docs/")) return "v8d";
  return "";
}
