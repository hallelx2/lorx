import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { NextConfig } from "next";
import { ROUTES } from "./src/module/app/routes";

/** The first 10 hex digits of a design stylesheet's SHA-256, for its cache-busting ?v=. */
const cssVersion = (sheet: string) =>
  createHash("sha256").update(readFileSync(join(process.cwd(), "public", "css", `${sheet}.css`))).digest("hex").slice(0, 10);

const nextConfig: NextConfig = {
  // Inlined into the bundle at build time (components/DesignHead.tsx): the Cloudflare Worker that
  // serves the site cannot read public/ at request time.
  env: { LORX_CSS_VERSION_LORX: cssVersion("lorx"), LORX_CSS_VERSION_APP: cssVersion("app"), LORX_CSS_VERSION_PUBLIC: cssVersion("public") },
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
    return Object.entries(ROUTES).map(([page, route]) => ({ source: `/${page}.html`, destination: route, permanent: true }));
  },
};

export default nextConfig;
