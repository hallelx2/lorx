import type { Metadata } from "next";
import { BenchmarksMain, bodyClass } from "@/module/public/generated/BenchmarksMain";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = {
  title: "Benchmarks · Lorx",
  description: "Lorx benchmark results against act, Forgejo Actions and GitLab Runner.",
};

export default function Page() {
  return (
    <>
      <BenchmarksMain />
      <PublicBehaviors bodyClass={bodyClass} />
    </>
  );
}
