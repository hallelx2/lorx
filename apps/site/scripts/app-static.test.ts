// Facts the app's screens state that live in other files: each is checked against its source, so a
// change there fails here. `bun test scripts/app-static.test.ts`.
// @ts-expect-error bun:test is Bun's own module; the site does not install Bun's type declarations.
import { describe, expect, mock, test } from "bun:test";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

mock.module("server-only", () => ({}));
mock.module("next/navigation", () => ({ useRouter: () => ({}), usePathname: () => "/", useSearchParams: () => new URLSearchParams(), useParams: () => ({}), redirect() {}, notFound() {} }));
const { MCP_TOOLS } = await import("@/module/app/views/IntegrationsView");
const { APP_ROUTES, HTML_REDIRECTS } = await import("@/lib/app-routes");

const SITE = fileURLToPath(new URL("..", import.meta.url));
const walk = (d: string): string[] => readdirSync(d).flatMap((f) => (statSync(join(d, f)).isDirectory() ? walk(join(d, f)) : [join(d, f)]));
const app = ["app", "actions", "code", "cr", "review"].flatMap((m) => walk(join(SITE, "src/module", m))).concat(walk(join(SITE, "src/app/(app)")));
const read = (p: string) => readFileSync(p, "utf8");

describe("the integrations page", () => {
  test("lists exactly the MCP server's tools", () => {
    const src = read(join(SITE, "../../crates/lorx-server/src/mcp/tools.rs"));
    const served = [...src.matchAll(/"name":\s*"([a-z_]+)"|^\s*tool\(\s*"([a-z_]+)"/gm)].map((m) => m[1] ?? m[2]);
    expect(served.length).toBeGreaterThan(5);
    expect([...MCP_TOOLS].sort()).toEqual([...new Set(served)].sort());
  });
});

describe("routes", () => {
  const pages = walk(join(SITE, "src/app")).filter((f) => f.endsWith("page.tsx")).map((f) => f.slice(join(SITE, "src/app").length).replace(/\/\([^)]*\)/g, "").replace(/\/page\.tsx$/, "") || "/");
  test("every signed-in route and every old address leads to a page", () => {
    for (const r of [...APP_ROUTES, ...Object.values(HTML_REDIRECTS)]) expect(pages.some((p) => p === r || p.startsWith(`${r}/`)), r).toBe(true);
  });
  test("every signed-in page outside a repository is behind the session check", () => {
    for (const p of pages.filter((p) => existsSync(join(SITE, "src/app/(app)", p, "page.tsx")) && !p.startsWith("/[owner]")))
      expect(APP_ROUTES.some((r) => p === r || p.startsWith(`${r}/`)), p).toBe(true);
  });
});

describe("no example data ships", () => {
  test("nothing from the design's sample account is in the app's code", () => {
    const sample = /Example data|anna-k|lorx-hosted-01|LX-\d{3}|Cycle 14|hallelx2|runner-images/;
    const hits = app.filter((f) => sample.test(read(f).replace(/^\s*(\/\/|\*|\/\*).*$/gm, "")));
    expect(hits.map((f) => f.slice(SITE.length))).toEqual([]);
  });
});
