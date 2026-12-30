import type { Metadata } from "next";
import { ProductMain, bodyClass } from "@/module/public/generated/ProductMain";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = {
  title: "Product · Lorx",
  description: "Lorx is a git-compatible code forge with CI built in.",
};

export default function Page() {
  return (
    <>
      <ProductMain />
      <PublicBehaviors bodyClass={bodyClass} />
    </>
  );
}
