import type { Metadata } from "next";
import { AboutMain, bodyClass } from "@/module/public/generated/AboutMain";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = {
  title: "About · Lorx",
  description: "Lorx is open source under AGPL-3.0 and written in Rust.",
};

export default function Page() {
  return (
    <>
      <AboutMain />
      <PublicBehaviors bodyClass={bodyClass} />
    </>
  );
}
