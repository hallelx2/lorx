import type { Metadata } from "next";
import { HomeView, homeMeta } from "@/module/site/views/HomeView";

export const metadata: Metadata = homeMeta;

export default function Page() {
  return <HomeView />;
}
