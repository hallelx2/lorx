// Account secrets reach a repository's jobs whether or not the page could list them.
// @ts-expect-error bun:test is Bun's own module; the site does not install Bun's type declarations.
import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { AccountSecrets } from "../src/module/code/views/SecretsView";

const html = (reaching: Parameters<typeof AccountSecrets>[0]["reaching"]) => renderToStaticMarkup(<AccountSecrets reaching={reaching} now={Date.now()} />);

test("secrets that could not be read are reported, not hidden", () => {
  expect(html({ ok: false, message: "The API did not answer." } as never)).toContain("Couldn&#x27;t load your account&#x27;s secrets");
});

test("no account secrets draws nothing", () => {
  expect(html({ ok: true, data: [] })).toBe("");
});
