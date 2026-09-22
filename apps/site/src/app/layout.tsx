import type { Metadata, Viewport } from "next";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { IconSprite } from "@/module/site/components/IconSprite";
import { Nav } from "@/module/site/components/Nav";

// Set the theme before first paint, from ?theme=, a saved choice, or the OS. Same as the handoff.
const themeScript = `(function(){try{var q=new URLSearchParams(location.search).get("theme"),t=(q==="dark"||q==="light")?q:localStorage.getItem("lorx-theme");if(t!=="dark"&&t!=="light")t=matchMedia("(prefers-color-scheme: dark)").matches?"dark":"light";document.documentElement.dataset.theme=t}catch(e){}})()`;

// The design system stylesheet is served untouched from public/, as in the handoff.
// Bundling it lets Next's CSS compiler rewrite oklch() colours, which changes color-mix() results.
const cssVersion = createHash("sha256").update(readFileSync(join(process.cwd(), "public/css/lorx.css"))).digest("hex").slice(0, 10);

export const metadata: Metadata = {
  metadataBase: new URL("https://lorx.dev"),
  title: "Lorx · The code forge that reviews before you push",
  description: "Lorx is a code forge built on plain git, with a native actions engine, an automatic review engine and bit, a Rust CLI.",
  icons: { icon: "/press/lorx-mark.svg" },
};

export const viewport: Viewport = { colorScheme: "light dark" };

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: themeScript }} />
        <link rel="stylesheet" href={`/css/lorx.css?v=${cssVersion}`} />
      </head>
      <body>
        <IconSprite />
        <Nav />
        {children}
        <div className="toast" role="status" aria-live="polite"></div>
      </body>
    </html>
  );
}
