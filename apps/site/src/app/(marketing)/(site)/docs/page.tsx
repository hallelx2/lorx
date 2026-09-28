// Hand-written: the docs home is live (HAL-1715), searching the real pages in content/docs.
// scripts/convert.mjs leaves a route file without its GENERATED banner alone.
import type { Metadata } from "next";
import { DocsHomeView, docsHomeMeta } from "@/module/docs/views/DocsHomeView";
import { searchIndex } from "@/module/docs/content.server";

export const metadata: Metadata = docsHomeMeta;

export default function Page() {
  return <DocsHomeView index={searchIndex()} />;
}
