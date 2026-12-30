import type { Metadata } from "next";
import { RegisterView } from "@/module/site/views/RegisterView";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = { title: "Sign up · Lorx", description: "Create a Lorx account." };

export default function Page() {
  return (
    <>
      <RegisterView initial="signup" />
      <PublicBehaviors />
    </>
  );
}
