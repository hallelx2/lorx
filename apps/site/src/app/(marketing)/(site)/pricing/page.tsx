import type { Metadata } from "next";
import { PricingMain, bodyClass } from "@/module/public/generated/PricingMain";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = {
  title: "Pricing · Lorx",
  description: "Lorx is free to start and self-host. Hosted plans are coming soon; prices are not decided yet.",
};

export default function Page() {
  return (
    <>
      <PricingMain />
      <PublicBehaviors bodyClass={bodyClass} />
    </>
  );
}
