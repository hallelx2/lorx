import type { Metadata, Viewport } from "next";
import { DesignHead } from "@/components/DesignHead";
import { IconSprite } from "@/module/site/components/IconSprite";
import { Nav } from "@/module/site/components/Nav";

export const metadata: Metadata = {
  metadataBase: new URL("https://lorx.space"),
  title: "Lorx · Fast CI that only runs what changed",
  description: "Fast CI that runs only the jobs your change touches and skips every step that already passed, with your code and reviews alongside. Free to start.",
  icons: { icon: "/press/lorx-mark.svg" },
};

export const viewport: Viewport = { colorScheme: "light dark" };

export default function MarketingLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" suppressHydrationWarning>
      <DesignHead sheets={["lorx"]} />
      <body>
        <IconSprite />
        <Nav />
        {children}
        <div className="toast" role="status" aria-live="polite"></div>
      </body>
    </html>
  );
}
