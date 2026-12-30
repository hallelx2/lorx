import type { Metadata, Viewport } from "next";
import { AppShell } from "@/module/app/layout/AppShell";
import { currentUser } from "@/lib/session.server";
import { navData } from "@/module/app/server/nav";

export const metadata: Metadata = {
  metadataBase: new URL("https://lorx.space"),
  title: "Lorx",
  icons: {
    icon: [
      { url: "/favicon.svg", type: "image/svg+xml" },
      { url: "/favicon.ico", sizes: "32x32" },
    ],
    apple: "/apple-touch-icon.png",
  },
  manifest: "/site.webmanifest",
  robots: { index: false },
};

export const viewport: Viewport = { colorScheme: "light" };

// The account menu's name. Access is decided by each page (requireSession), not here: layouts
// are not re-run on every navigation, and a failure here must not hide the page's own answer.
export default async function AppLayout({ children }: { children: React.ReactNode }) {
  const me = await currentUser().catch(() => null);
  // Not awaited: the sidebar streams in. A failure leaves it without repositories, never the page.
  const nav = me
    ? navData(me.username).catch((e: unknown) => {
        console.warn("sidebar:", e);
        return null;
      })
    : undefined;
  return (
    <AppShell username={me?.username} nav={nav}>
      {children}
    </AppShell>
  );
}
