import type { Metadata, Viewport } from "next";
import { DesignHead } from "@/components/DesignHead";
import { IconSprite } from "@/module/site/components/IconSprite";
import { Nav } from "@/module/site/components/Nav";

export const metadata: Metadata = {
  metadataBase: new URL("https://lorx.hallelx2.com"),
  title: "Lorx · The code forge that reviews before you push",
  description: "Lorx is a code forge built on plain git, with a native actions engine, an automatic review engine and bit, a Rust CLI.",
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
