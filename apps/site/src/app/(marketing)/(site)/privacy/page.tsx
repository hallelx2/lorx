import type { Metadata } from "next";
import { PrivacyMain } from "@/module/public/generated/PrivacyMain";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = { title: "Privacy · Lorx", description: "Lorx privacy.", robots: { index: false } };

export default function Page() {
  return (
    <>
      <PrivacyMain />
      <PublicBehaviors />
    </>
  );
}
