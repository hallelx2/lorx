import type { Metadata } from "next";
import { RegisterView, registerMeta } from "@/module/site/views/RegisterView";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = registerMeta;

export default function Page() {
  return (
    <>
      <RegisterView />
      <PublicBehaviors />
    </>
  );
}
