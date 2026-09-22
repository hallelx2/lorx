import type { Metadata } from "next";
import { AboutView, aboutMeta } from "@/module/site/views/AboutView";

export const metadata: Metadata = aboutMeta;

export default function Page() {
  return <AboutView />;
}
