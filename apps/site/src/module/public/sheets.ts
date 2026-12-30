/** Stylesheets the approved mockup loads for a public path, in that order. */
export function sheetsFor(pathname: string): string[] {
  const base = ["site", "v5"];
  if (pathname === "/") return [...base, "v6", "v8-hero", "fixes"];
  if (pathname === "/benchmarks") return [...base, "v7-ill", "v7-pages", "v8-bench", "fixes"];
  if (pathname === "/product" || pathname === "/bit" || pathname === "/runners" || pathname === "/integrations") {
    return [...base, "v7-ill", "v7-pages", "fixes"];
  }
  if (pathname === "/docs" || pathname.startsWith("/docs/")) return [...base, "v7-ill", "v8-docs", "fixes"];
  return [...base, "fixes"];
}

export function bodyClassFor(pathname: string): string {
  if (pathname === "/benchmarks") return "v7 v8b";
  if (pathname === "/product" || pathname === "/bit" || pathname === "/runners" || pathname === "/integrations") return "v7";
  if (pathname === "/docs") return "v8d v8d-home";
  if (pathname.startsWith("/docs/")) return "v8d";
  return "";
}
