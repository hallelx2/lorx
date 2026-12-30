// Set the theme before first paint, from ?theme=, a saved choice, or the OS. Same as the handoff.
const themeScript = `(function(){try{var q=new URLSearchParams(location.search).get("theme"),t=(q==="dark"||q==="light")?q:localStorage.getItem("lorx-theme");if(t!=="dark"&&t!=="light")t=matchMedia("(prefers-color-scheme: dark)").matches?"dark":"light";document.documentElement.dataset.theme=t}catch(e){}})()`;

// Design stylesheets are served untouched from public/css, as in the handoff: bundling them
// lets Next's CSS compiler rewrite oklch() colours, which changes color-mix() results. Each URL
// carries a hash of its file so a new deploy is never served a stale sheet. next.config.ts
// computes the hashes at build time: the Worker this runs in has no filesystem to read them from.
const VERSIONS: Record<"lorx" | "app" | "public", string | undefined> = {
  lorx: process.env.LORX_CSS_VERSION_LORX,
  app: process.env.LORX_CSS_VERSION_APP,
  public: process.env.LORX_CSS_VERSION_PUBLIC,
};
const version = (sheet: "lorx" | "app" | "public") => VERSIONS[sheet] ?? "dev";

/** The handoff's <head>: theme bootstrap, then its stylesheets in order. Public pages use `public`. */
export function DesignHead({ sheets, theme = true }: { sheets: ("lorx" | "app" | "public")[]; theme?: boolean }) {
  return (
    <head>
      {theme ? <script dangerouslySetInnerHTML={{ __html: themeScript }} /> : null}
      {sheets.map((s) => (
        <link key={s} rel="stylesheet" href={`/css/${s}.css?v=${version(s)}`} />
      ))}
    </head>
  );
}
