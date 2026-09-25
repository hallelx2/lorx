import { DesignHead } from "@/components/DesignHead";
import { IconSprite } from "@/module/site/components/IconSprite";
import { AppBar } from "../components/AppBar";
import { AppDialogs } from "../components/AppDialogs";
import { AppSprite } from "../components/AppSprite";

/**
 * The signed-in product's document: <body class="app"> with the Geist type, the sprites,
 * app bar, dialogs and toast from design-source/site/js/app.js. Used by the (app) root
 * layout and by the global 404, which renders outside every layout. `username` is the
 * signed-in account, for the account menu.
 */
export function AppShell({ children, username }: { children: React.ReactNode; username?: string }) {
  return (
    <html lang="en" suppressHydrationWarning>
      <DesignHead sheets={["lorx", "app"]} />
      <body className="app" data-page="app">
        <AppSprite />
        <IconSprite />
        <AppBar username={username} />
        {children}
        <AppDialogs username={username} />
        <div className="toast" role="status" aria-live="polite"></div>
      </body>
    </html>
  );
}
