import type { Metadata } from "next";
import { PricingView, pricingMeta } from "@/module/site/views/PricingView";

export const metadata: Metadata = pricingMeta;

export default function Page() {
  return <PricingView />;
}
