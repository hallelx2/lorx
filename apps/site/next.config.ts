import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { NextConfig } from "next";
import { HTML_REDIRECTS } from "./src/lib/app-routes";

/** The first 10 hex digits of a design stylesheet's SHA-256, for its cache-busting ?v=. */
const cssVersion = (sheet: string, dir = "") =>
  createHash("sha256")
    .update(readFileSync(join(process.cwd(), "public", "css", dir, `${sheet}.css`)))
    .digest("hex")
    .slice(0, 10);

const nextConfig: NextConfig = {
  // Inlined into the bundle at build time (components/DesignHead.tsx): the Cloudflare Worker that
  // serves the site cannot read public/ at request time.
  env: {
    LORX_CSS_VERSION_LORX: cssVersion("lorx"),
    LORX_CSS_VERSION_DASH: cssVersion("dash"),
    LORX_CSS_VERSION_DASHAPP: cssVersion("dash-app"),
    LORX_CSS_VERSION_PUBLIC: cssVersion("public"),
    LORX_CSS_VERSION_SITE: cssVersion("site", "design"),
    LORX_CSS_VERSION_V5: cssVersion("v5", "design"),
    LORX_CSS_VERSION_V6: cssVersion("v6", "design"),
    LORX_CSS_VERSION_V7ILL: cssVersion("v7-ill", "design"),
    LORX_CSS_VERSION_V7PAGES: cssVersion("v7-pages", "design"),
    LORX_CSS_VERSION_V8HERO: cssVersion("v8-hero", "design"),
    LORX_CSS_VERSION_V8BENCH: cssVersion("v8-bench", "design"),
    LORX_CSS_VERSION_V8DOCS: cssVersion("v8-docs", "design"),
    LORX_CSS_VERSION_FIXES: cssVersion("fixes", "design"),
    LORX_CSS_VERSION_AUTH: cssVersion("auth", "design"),
  },
  // Two root layouts (marketing and app) need the global 404 to render unmatched URLs.
  experimental: { globalNotFound: true },
  // The installers and the agent skill as text, whatever the extension's default type: Windows
  // PowerShell 5.1's `irm | iex` wants a string, and a browser should show the file rather than
  // download it.
  async headers() {
    return ["/install.sh", "/install.ps1", "/skills/lorx/SKILL.md"].map((source) => ({
      source,
      headers: [
        { key: "Content-Type", value: "text/plain; charset=utf-8" },
        { key: "Cache-Control", value: "public, max-age=300" },
        { key: "X-Content-Type-Options", value: "nosniff" },
      ],
    }));
  },
  // Each docs page as Markdown, for agents (HAL-1715): /docs/<section>/<page>.md. As an array,
  // these are checked before dynamic routes, so the page route never sees the ".md".
  async rewrites() {
    return [{ source: "/docs/:section/:page.md", destination: "/docs/md/:section/:page" }];
  },
  // The handoff used page.html URLs; keep old links working for every page.
  async redirects() {
    return Object.entries(HTML_REDIRECTS).map(([page, route]) => ({ source: `/${page}.html`, destination: route, permanent: true }));
  },
};

export default nextConfig;
