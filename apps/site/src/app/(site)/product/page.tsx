import type { Metadata } from "next";
import { ProductView, productMeta } from "@/module/site/views/ProductView";

export const metadata: Metadata = productMeta;

export default function Page() {
  return <ProductView />;
}
