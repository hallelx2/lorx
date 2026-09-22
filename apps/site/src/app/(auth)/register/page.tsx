import type { Metadata } from "next";
import { RegisterView, registerMeta } from "@/module/site/views/RegisterView";

export const metadata: Metadata = registerMeta;

export default function Page() {
  return <RegisterView />;
}
