import { Suspense } from "react";
import { DesignHead } from "@/components/DesignHead";
import { IconSprite } from "@/module/site/components/IconSprite";
import { AppDialogs } from "../components/AppDialogs";
import { Sidebar } from "../components/Sidebar";
import { MobileTabs, TopBar } from "../components/TopBar";
import type { NavData } from "../server/nav";

function Chrome({ username, nav }: { username?: string; nav: NavData | null }) {
  return (
    <>
      <TopBar username={username} nav={nav} />
      <Sidebar username={username} nav={nav} />
    </>
  );
}

async function LoadedChrome({ username, nav }: { username?: string; nav: Promise<NavData | null> }) {
  return <Chrome username={username} nav={await nav} />;
}

/**
 * The signed-in product's document: the design's frame (top bar, sidebar, page), the dialogs and
 * the toast. Used by the (app) root layout and by the global 404, which renders outside every
 * layout. `nav` streams in: the page never waits for the sidebar's repositories.
 */
export function AppShell({ children, username, nav }: { children: React.ReactNode; username?: string; nav?: Promise<NavData | null> }) {
  return (
    <html lang="en" suppressHydrationWarning>
      <DesignHead sheets={["dash", "dash-app"]} theme={false} sidebar />
      <body className="app" data-page="app">
        <IconSprite />
        <div className="frame">
          <Suspense fallback={<Chrome username={username} nav={null} />}>{nav ? <LoadedChrome username={username} nav={nav} /> : <Chrome username={username} nav={null} />}</Suspense>
          {children}
        </div>
        <div className="veil" data-drawer="" aria-hidden="true" />
        <Suspense fallback={null}>
          <MobileTabs username={username} />
        </Suspense>
        <AppDialogs username={username} />
        <div className="toast" role="status" aria-live="polite" />
      </body>
    </html>
  );
}
