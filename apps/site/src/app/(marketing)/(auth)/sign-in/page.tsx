import type { Metadata } from "next";
import { RegisterView } from "@/module/site/views/RegisterView";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = { title: "Sign in · Lorx", description: "Sign in to Lorx." };

export default function Page() {
  return (
    <>
      <RegisterView initial="signin" />
      <PublicBehaviors />
    </>
  );
}
