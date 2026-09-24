import type { Metadata, Viewport } from "next";
import { AppShell } from "@/module/app/layout/AppShell";
import { currentUser } from "@/lib/session.server";

export const metadata: Metadata = {
  metadataBase: new URL("https://lorx.hallelx2.com"),
  title: "Lorx",
  icons: { icon: "/press/lorx-mark.svg" },
  robots: { index: false },
};

export const viewport: Viewport = { colorScheme: "light dark" };

// The account menu's name. Access is decided by each page (requireSession), not here: layouts
// are not re-run on every navigation, and a failure here must not hide the page's own answer.
export default async function AppLayout({ children }: { children: React.ReactNode }) {
  const me = await currentUser().catch(() => null);
  return <AppShell username={me?.username}>{children}</AppShell>;
}
