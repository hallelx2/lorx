import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  // The handoff used page.html URLs; keep old links working.
  async redirects() {
    return ["product", "pricing", "docs", "about", "company", "register"]
      .map((p) => ({ source: `/${p}.html`, destination: `/${p}`, permanent: true }))
      .concat({ source: "/index.html", destination: "/", permanent: true });
  },
};

export default nextConfig;
