import type { Metadata, Viewport } from "next";
import { DesignHead } from "@/components/DesignHead";
import { IconSprite } from "@/module/site/components/IconSprite";
import { Nav } from "@/module/site/components/Nav";

export const metadata: Metadata = {
  metadataBase: new URL("https://lorx.space"),
  title: "Lorx · Your code, your reviews and your CI, together",
  description: "Host your code on Lorx, review every change in one place, and run your CI before you push. Free for every repository.",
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
