// External GitHub checks and Linear issue links on the commit, run and change request pages.
// @ts-expect-error bun:test is Bun's own module; the site does not install Bun's type declarations.
import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { ExternalChecks, LinearIssues } from "../src/module/code/components/ExternalChecks";

test("Cloudflare and Vercel results render with their links", () => {
  const html = renderToStaticMarkup(
    <ExternalChecks
      checks={{
        checks: [
          {
            kind: "check_run",
            name: "Cloudflare Pages",
            provider: "Cloudflare Pages",
            status: "completed",
            conclusion: "success",
            details_url: "https://dash.cloudflare.example/pages/app",
            html_url: null,
            description: null,
          },
        ],
        deployments: [
          {
            environment: "Preview",
            provider: "vercel[bot]",
            status: "success",
            environment_url: "https://app-git-feature.vercel.example",
            log_url: null,
          },
        ],
      }}
    />,
  );
  expect(html).toContain("Cloudflare Pages");
  expect(html).toContain("https://dash.cloudflare.example/pages/app");
  expect(html).toContain("Preview");
  expect(html).toContain("https://app-git-feature.vercel.example");
});

test("Linear issue keys render as links", () => {
  const html = renderToStaticMarkup(
    <LinearIssues issues={[{ key: "HAL-1234", url: "https://linear.app/issue/HAL-1234" }]} />,
  );
  expect(html).toContain("HAL-1234");
  expect(html).toContain("https://linear.app/issue/HAL-1234");
});

test("nothing is drawn when there are no external results", () => {
  expect(renderToStaticMarkup(<ExternalChecks checks={{ checks: [], deployments: [] }} />)).toBe("");
  expect(renderToStaticMarkup(<LinearIssues issues={[]} />)).toBe("");
});
