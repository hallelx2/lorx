import type { Metadata } from "next";
import { TermsMain } from "@/module/public/generated/TermsMain";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = { title: "Terms · Lorx", description: "Lorx terms.", robots: { index: false } };

export default function Page() {
  return (
    <>
      <TermsMain />
      <PublicBehaviors />
    </>
  );
}
