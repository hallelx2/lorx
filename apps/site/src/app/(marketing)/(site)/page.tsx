import type { Metadata } from "next";
import { HomeMain, bodyClass } from "@/module/public/generated/HomeMain";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = {
  title: "Lorx — CI that only runs what changed",
  description: "Lorx is an open-source code forge. Workflows plan into one graph, shared steps run once, and a step that already passed is skipped.",
};

export default function Page() {
  return (
    <>
      <HomeMain />
      <PublicBehaviors bodyClass={bodyClass} />
    </>
  );
}
