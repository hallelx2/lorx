import type { Metadata } from "next";
import { BitMain, bodyClass } from "@/module/public/generated/BitMain";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = { title: "bit · Lorx", description: "bit is git with Lorx built in." };

export default function Page() {
  return (
    <>
      <BitMain />
      <PublicBehaviors bodyClass={bodyClass} />
    </>
  );
}
