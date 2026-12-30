import type { Metadata } from "next";
import { DocsHomeView, docsHomeMeta } from "@/module/docs/views/DocsHomeView";
import { allDocs, searchIndex } from "@/module/docs/content.server";

export const metadata: Metadata = docsHomeMeta;

export default function Page() {
  const titles = Object.fromEntries(allDocs().map((d) => [`${d.section}/${d.page}`, d.title]));
  return <DocsHomeView index={searchIndex()} titles={titles} />;
}
