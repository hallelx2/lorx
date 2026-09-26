import type { NextConfig } from "next";
import { ROUTES } from "./src/module/app/routes";

const nextConfig: NextConfig = {
  // Two root layouts (marketing and app) need the global 404 to render unmatched URLs.
  experimental: { globalNotFound: true },
  // The installers as text, whatever the extension's default type: Windows PowerShell 5.1's
  // `irm | iex` wants a string, and a browser should show the script rather than download it.
  async headers() {
    return ["/install.sh", "/install.ps1"].map((source) => ({
      source,
      headers: [
        { key: "Content-Type", value: "text/plain; charset=utf-8" },
        { key: "Cache-Control", value: "public, max-age=300" },
        { key: "X-Content-Type-Options", value: "nosniff" },
      ],
    }));
  },
  // The handoff used page.html URLs; keep old links working for every page.
  async redirects() {
    return Object.entries(ROUTES).map(([page, route]) => ({ source: `/${page}.html`, destination: route, permanent: true }));
  },
};

export default nextConfig;
