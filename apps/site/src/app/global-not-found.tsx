import type { Metadata } from "next";
import { DesignHead } from "@/components/DesignHead";
import { NotFoundMain } from "@/module/public/generated/NotFoundMain";
import { PublicFooter } from "@/module/public/components/PublicFooter";
import { PublicNav } from "@/module/public/components/PublicNav";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = { title: "Page not found · Lorx", icons: { icon: "/press/lorx-mark.svg" }, robots: { index: false } };

export default function GlobalNotFound() {
  return (
    <html lang="en">
      <DesignHead sheets={["site", "v5", "fixes"]} theme={false} />
      <body id="top">
        <PublicNav />
        <NotFoundMain />
        <PublicFooter />
        <PublicBehaviors />
      </body>
    </html>
  );
}
