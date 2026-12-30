import type { Metadata } from "next";
import { IntegrationsMain, bodyClass } from "@/module/public/generated/IntegrationsMain";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = { title: "Integrations · Lorx", description: "Checks on GitHub. Context for agents." };

export default function Page() {
  return (
    <>
      <IntegrationsMain />
      <PublicBehaviors bodyClass={bodyClass} />
    </>
  );
}
