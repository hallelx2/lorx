import type { Metadata } from "next";
import { DocsView, docsMeta } from "@/module/site/views/DocsView";

export const metadata: Metadata = docsMeta;

export default function Page() {
  return <DocsView />;
}
