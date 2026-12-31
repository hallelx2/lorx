import type { Metadata } from "next";
import { DesignHead } from "@/components/DesignHead";
import { NotFoundMain } from "@/module/public/generated/NotFoundMain";
import { PublicFooter } from "@/module/public/components/PublicFooter";
import { PublicNav } from "@/module/public/components/PublicNav";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";
import { docsUrl } from "@/module/public/hosts.server";
import { sheetsFor } from "@/module/public/sheets";
import { siteSocial } from "@/module/public/social";

export const metadata: Metadata = {
  title: "Page not found · Lorx",
  icons: {
    icon: [
      { url: "/favicon.svg", type: "image/svg+xml" },
      { url: "/favicon.ico", sizes: "32x32" },
    ],
    apple: "/apple-touch-icon.png",
  },
  manifest: "/site.webmanifest",
  robots: { index: false },
  ...siteSocial,
};

export default async function GlobalNotFound() {
  return (
    <html lang="en">
      <DesignHead sheets={sheetsFor("/")} theme={false} />
      <body id="top">
        <PublicNav docsHref={await docsUrl()} />
        <NotFoundMain />
        <PublicFooter />
        <PublicBehaviors />
      </body>
    </html>
  );
}
