import type { Metadata } from "next";
import { DocsHomeView, docsHomeMeta } from "@/module/docs/views/DocsHomeView";
import { allDocs, searchIndex } from "@/module/docs/content.server";
import { docsBase } from "@/module/public/hosts.server";
import { DOCS_ORIGIN } from "@/module/public/hosts";
import { docsSocial } from "@/module/public/social";

export const metadata: Metadata = {
  ...docsHomeMeta,
  alternates: { canonical: `${DOCS_ORIGIN}/` },
  ...docsSocial,
};

export default async function Page() {
  const titles = Object.fromEntries(allDocs().map((d) => [`${d.section}/${d.page}`, d.title]));
  const base = await docsBase();
  return <DocsHomeView index={searchIndex(base)} titles={titles} base={base} />;
}
