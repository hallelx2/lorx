import type { Metadata, Viewport } from "next";
import { DesignHead } from "@/components/DesignHead";
import { IconSprite } from "@/module/site/components/IconSprite";

export const metadata: Metadata = {
  metadataBase: new URL("https://lorx.space"),
  title: "Lorx · CI that only runs what changed",
  description: "Lorx is an open-source code forge. Workflows plan into one graph, shared steps run once, and a step that already passed is skipped.",
  icons: { icon: "/press/lorx-mark.svg" },
};

export const viewport: Viewport = { colorScheme: "light" };

export default function MarketingLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <DesignHead sheets={["public"]} theme={false} />
      <body>
        <IconSprite />
        {children}
        <div className="toast" role="status" aria-live="polite"></div>
      </body>
    </html>
  );
}
