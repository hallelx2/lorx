// Set the theme before first paint, from ?theme=, a saved choice, or the OS. Same as the handoff.
const themeScript = `(function(){try{var q=new URLSearchParams(location.search).get("theme"),t=(q==="dark"||q==="light")?q:localStorage.getItem("lorx-theme");if(t!=="dark"&&t!=="light")t=matchMedia("(prefers-color-scheme: dark)").matches?"dark":"light";document.documentElement.dataset.theme=t}catch(e){}})()`;

// The dashboard's sidebar stays as it was left, from before first paint.
const sidebarScript = `try{if(localStorage.getItem("lorx-sidebar")==="collapsed")document.documentElement.classList.add("sb-c")}catch(e){}`;

// Design stylesheets are served untouched from public/css, as in the handoff: bundling them
// lets Next's CSS compiler rewrite oklch() colours, which changes color-mix() results. Each URL
// carries a hash of its file so a new deploy is never served a stale sheet. next.config.ts
// computes the hashes at build time: the Worker this runs in has no filesystem to read them from.
const VERSIONS: Record<string, string | undefined> = {
  lorx: process.env.LORX_CSS_VERSION_LORX,
  dash: process.env.LORX_CSS_VERSION_DASH,
  "dash-app": process.env.LORX_CSS_VERSION_DASHAPP,
  public: process.env.LORX_CSS_VERSION_PUBLIC,
  site: process.env.LORX_CSS_VERSION_SITE,
  v5: process.env.LORX_CSS_VERSION_V5,
  v6: process.env.LORX_CSS_VERSION_V6,
  "v7-ill": process.env.LORX_CSS_VERSION_V7ILL,
  "v7-pages": process.env.LORX_CSS_VERSION_V7PAGES,
  "v8-hero": process.env.LORX_CSS_VERSION_V8HERO,
  "v8-bench": process.env.LORX_CSS_VERSION_V8BENCH,
  "v8-docs": process.env.LORX_CSS_VERSION_V8DOCS,
  fixes: process.env.LORX_CSS_VERSION_FIXES,
  auth: process.env.LORX_CSS_VERSION_AUTH,
};
const version = (sheet: string) => VERSIONS[sheet] ?? "dev";

const DESIGN = new Set(["site", "v5", "v6", "v7-ill", "v7-pages", "v8-hero", "v8-bench", "v8-docs", "auth", "fixes"]);

/** The handoff's <head>: theme bootstrap, then its stylesheets in order. Public pages use the mockup sheets. */
export function DesignHead({ sheets, theme = true, sidebar = false }: { sheets: string[]; theme?: boolean; sidebar?: boolean }) {
  return (
    <head>
      {theme ? <script dangerouslySetInnerHTML={{ __html: themeScript }} /> : null}
      <link rel="icon" href="/favicon.svg" type="image/svg+xml" />
      <link rel="icon" href="/favicon.ico" sizes="32x32" />
      <link rel="apple-touch-icon" href="/apple-touch-icon.png" />
      <link rel="manifest" href="/site.webmanifest" />
      <meta name="theme-color" content="#1c1c1c" />
      {sidebar ? <script dangerouslySetInnerHTML={{ __html: sidebarScript }} /> : null}
      {sheets.includes("dash") ? <link rel="preload" href="/fonts/host-grotesk-2.woff2" as="font" type="font/woff2" crossOrigin="anonymous" /> : null}
      {sheets.includes("site") ? <link rel="preload" href="/fonts/host-grotesk-var.ttf" as="font" type="font/ttf" crossOrigin="anonymous" /> : null}
      {sheets.map((s) => (
        <link key={s} rel="stylesheet" href={DESIGN.has(s) ? `/css/design/${s}.css?v=${version(s)}` : `/css/${s}.css?v=${version(s)}`} />
      ))}
    </head>
  );
}
