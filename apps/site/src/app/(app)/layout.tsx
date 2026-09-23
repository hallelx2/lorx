import type { Metadata, Viewport } from "next";
import { AppShell } from "@/module/app/layout/AppShell";

export const metadata: Metadata = {
  metadataBase: new URL("https://lorx.hallelx2.com"),
  title: "Lorx",
  icons: { icon: "/press/lorx-mark.svg" },
  robots: { index: false },
};

export const viewport: Viewport = { colorScheme: "light dark" };

export default function AppLayout({ children }: { children: React.ReactNode }) {
  return <AppShell>{children}</AppShell>;
}
