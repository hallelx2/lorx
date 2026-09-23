import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";

// Set the theme before first paint, from ?theme=, a saved choice, or the OS. Same as the handoff.
const themeScript = `(function(){try{var q=new URLSearchParams(location.search).get("theme"),t=(q==="dark"||q==="light")?q:localStorage.getItem("lorx-theme");if(t!=="dark"&&t!=="light")t=matchMedia("(prefers-color-scheme: dark)").matches?"dark":"light";document.documentElement.dataset.theme=t}catch(e){}})()`;

// Design stylesheets are served untouched from public/css, as in the handoff: bundling them
// lets Next's CSS compiler rewrite oklch() colours, which changes color-mix() results.
const version = (sheet: string) =>
  createHash("sha256").update(readFileSync(join(process.cwd(), `public/css/${sheet}.css`))).digest("hex").slice(0, 10);

/** The handoff's <head>: theme bootstrap, then its stylesheets in order. */
export function DesignHead({ sheets }: { sheets: ("lorx" | "app")[] }) {
  return (
    <head>
      <script dangerouslySetInnerHTML={{ __html: themeScript }} />
      {sheets.map((s) => (
        <link key={s} rel="stylesheet" href={`/css/${s}.css?v=${version(s)}`} />
      ))}
    </head>
  );
}
