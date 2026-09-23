import type { NextConfig } from "next";
import { ROUTES } from "./src/module/app/routes";

const nextConfig: NextConfig = {
  // Two root layouts (marketing and app) need the global 404 to render unmatched URLs.
  experimental: { globalNotFound: true },
  // The handoff used page.html URLs; keep old links working for every page.
  async redirects() {
    return Object.entries(ROUTES).map(([page, route]) => ({ source: `/${page}.html`, destination: route, permanent: true }));
  },
};

export default nextConfig;
