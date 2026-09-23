import type { Metadata } from "next";
import { AppShell } from "@/module/app/layout/AppShell";
import { ErrorView } from "@/module/app/views/ErrorView";

// Any URL that matches no route gets the design's 404 (design-source/site/error.html) inside the app shell.
export const metadata: Metadata = { title: "Not found · Lorx", icons: { icon: "/press/lorx-mark.svg" }, robots: { index: false } };

export default function GlobalNotFound() {
  return (
    <AppShell>
      <ErrorView />
    </AppShell>
  );
}
