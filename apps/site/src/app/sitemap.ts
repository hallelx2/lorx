import type { MetadataRoute } from "next";
import { ALL } from "@/module/docs/nav";
import { DOCS_ORIGIN, SITE_ORIGIN } from "@/module/public/hosts";

const SITE_PATHS = ["/", "/product", "/benchmarks", "/bit", "/pricing", "/runners", "/integrations", "/about", "/changelog", "/privacy", "/terms"];

export default function sitemap(): MetadataRoute.Sitemap {
  return [
    ...SITE_PATHS.map((path) => ({ url: `${SITE_ORIGIN}${path === "/" ? "/" : path}` })),
    { url: `${DOCS_ORIGIN}/` },
    ...ALL.map(([section, page]) => ({ url: `${DOCS_ORIGIN}/${section}/${page}` })),
  ];
}
