import type { Metadata } from "next";
import { RunnersMain, bodyClass } from "@/module/public/generated/RunnersMain";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = { title: "Runners · Lorx", description: "Your machines. Your forge." };

export default function Page() {
  return (
    <>
      <RunnersMain />
      <PublicBehaviors bodyClass={bodyClass} />
    </>
  );
}
