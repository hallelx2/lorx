// /docs/<section>/<page> (HAL-1715): built at deploy time from content/docs. Anything else 404s.
import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { ALL } from "@/module/docs/nav";
import { allDocs, getDoc, neighbours } from "@/module/docs/content.server";
import { DocsPageView } from "@/module/docs/views/DocsPageView";
import { docsBase } from "@/module/public/hosts.server";
import { DOCS_ORIGIN } from "@/module/public/hosts";
import { docsSocial } from "@/module/public/social";

type Params = { section: string; page: string };

export const dynamicParams = false;

export function generateStaticParams(): Params[] {
  return ALL.map(([section, page]) => ({ section, page }));
}

export async function generateMetadata({ params }: { params: Promise<Params> }): Promise<Metadata> {
  const { section, page } = await params;
  const doc = getDoc(section, page);
  return doc ? { title: `${doc.title} · Lorx docs`, description: doc.description, alternates: { canonical: `${DOCS_ORIGIN}/${section}/${page}` }, ...docsSocial } : {};
}

export default async function Page({ params }: { params: Promise<Params> }) {
  const { section, page } = await params;
  const doc = getDoc(section, page);
  if (!doc) notFound();
  const titles = Object.fromEntries(allDocs().map((d) => [`${d.section}/${d.page}`, d.title]));
  const { prev, next } = neighbours(section, page);
  return <DocsPageView doc={doc} titles={titles} prev={prev} next={next} base={await docsBase()} />;
}
