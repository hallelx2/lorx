import type { Metadata, Viewport } from "next";
import { headers } from "next/headers";
import { DesignHead } from "@/components/DesignHead";
import { IconSprite } from "@/module/site/components/IconSprite";
import { bodyClassFor, sheetsFor } from "@/module/public/sheets";

export const metadata: Metadata = {
  metadataBase: new URL("https://lorx.space"),
  title: "Lorx · CI that only runs what changed",
  description: "Lorx is an open-source code forge. Workflows plan into one graph, shared steps run once, and a step that already passed is skipped.",
  icons: { icon: "/press/lorx-mark.svg" },
};

export const viewport: Viewport = { colorScheme: "light" };

export default async function MarketingLayout({ children }: { children: React.ReactNode }) {
  const pathname = (await headers()).get("x-lorx-path") ?? "/";
  return (
    <html lang="en">
      <DesignHead sheets={sheetsFor(pathname)} theme={false} />
      <body id="top" className={bodyClassFor(pathname) || undefined}>
        <IconSprite />
        {children}
        <div className="toast" role="status" aria-live="polite"></div>
      </body>
    </html>
  );
}
