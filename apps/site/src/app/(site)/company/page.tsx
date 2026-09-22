import type { Metadata } from "next";
import { CompanyView, companyMeta } from "@/module/site/views/CompanyView";

export const metadata: Metadata = companyMeta;

export default function Page() {
  return <CompanyView />;
}
