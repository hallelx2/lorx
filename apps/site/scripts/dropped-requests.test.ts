// One API request whose connection drops must not take a page down.
// `bun test scripts/dropped-requests.test.ts`.
// @ts-expect-error bun:test is Bun's own module; the site does not install Bun's type declarations.
import { afterEach, beforeEach, expect, mock, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";

mock.module("server-only", () => ({}));
mock.module("next/headers", () => ({ headers: async () => new Headers({ cookie: "s=1" }) }));
mock.module("next/navigation", () => ({ useRouter: () => ({}), usePathname: () => "/", useSearchParams: () => new URLSearchParams(), useParams: () => ({}), notFound() {}, redirect() {} }));
process.env.LORX_API_ORIGIN = "http://api.test";
const { accountRuns } = await import("@/module/actions/data.server");
const { fetchRetryingReads } = await import("@/lib/api.server");

const { IntegrationsView } = await import("@/module/app/views/IntegrationsView");

const real = globalThis.fetch;
const warn = console.warn;
let calls: string[] = [];
/** Answers every request, except that the first `drops` to a path containing `name` throw. */
function api(name: string, drops: number, status = 200, why = "Network connection lost.") {
  globalThis.fetch = (async (req: Request) => {
    const { pathname } = new URL(req.url);
    calls.push(pathname);
    if (pathname.includes(name) && drops-- > 0) throw new Error(why);
    return Response.json({ items: [], next_before: null }, { status });
  }) as unknown as typeof fetch;
}
beforeEach(() => {
  calls = [];
  console.warn = () => {};
});
afterEach(() => {
  globalThis.fetch = real;
  console.warn = warn;
});

const repos = ["a", "b", "c"].map((name) => ({ owner: { username: "u" }, name, default_branch: "main", empty: false, viewer: { can: [] } }));
const failed = async () => (await accountRuns(repos)).filter((r) => r.failed).map((r) => r.name);

test("a read that drops once is tried again and nothing is lost", async () => {
  api("/b/", 1);
  expect(await failed()).toEqual([]);
  expect(calls.length).toBe(4);
});

test("a read that keeps dropping fails its own repository only", async () => {
  api("/b/", 9);
  expect(await failed()).toEqual(["b"]);
});

test("an error answer is not retried", async () => {
  api("none", 0, 500);
  expect(await failed()).toEqual(["a", "b", "c"]);
  expect(calls.length).toBe(3);
});

test("a write that drops is never sent twice", async () => {
  api("/x", 9);
  await expect(fetchRetryingReads(new Request("http://api.test/x", { method: "POST", body: "{}" }))).rejects.toThrow("Network connection lost.");
  expect(calls.length).toBe(1);
});

test("a page past Cloudflare's request limit does not retry", async () => {
  api("/runs", 99, 200, "Too many subrequests by single Worker invocation.");
  expect(await failed()).toEqual(["a", "b", "c"]);
  expect(calls.length).toBe(3);
});

test("integrations say a repository's runs were not read, not that it has none", () => {
  const html = (run: "unread" | null) =>
    renderToStaticMarkup(
      IntegrationsView({
        data: { linked: [{ owner: "u", name: "a", link: { full_name: "acme/a", enabled: true } as never, run }], unread: [], repos: [], tokens: { ok: true, data: [] } },
        mcpUrl: "https://x.test/mcp",
        now: 0,
      }),
    );
  expect(html("unread")).toContain("couldn&#x27;t read its runs");
  expect(html(null)).toContain("no run yet");
});
