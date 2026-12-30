// Turns rendered Markdown into the approved docs components: numbered steps,
// command cards, and the callout already used for notes.
export function decorateDoc(section: string, page: string, html: string): string {
  const body =
    section === "bit" && page === "reference" ? commandReference(html)
    : section === "ci" && page === "workflows" ? numberedSections(html)
    : numberedSteps(html);
  return wrapTables(body);
}

function wrapTables(html: string): string {
  return html.replace(/<table(\s[^>]*)?>/g, '<div class="tbl-wrap"><table class="tbl"$1>').replace(/<\/table>/g, "</table></div>");
}

function numberedSections(html: string): string {
  const parts = html.split(/(?=<h2\b)/);
  if (parts.length < 2) return html;
  return parts[0] + parts.slice(1).map((chunk) => `<section class="dsec">${chunk}</section>`).join("");
}

function numberedSteps(html: string): string {
  const parts = html.split(/(?=<h2\b)/);
  if (parts.length < 2) return html;
  const lead = parts[0];
  const steps = parts.slice(1).map((chunk, i) => {
    const n = String(i + 1).padStart(2, "0");
    return `<section class="dstep" data-n="${n}">${chunk}</section>`;
  });
  return `${lead}<div class="dsteps">${steps.join("")}</div>`;
}

function commandReference(html: string): string {
  const parts = html.split(/(?=<h2\b)/);
  const lead = parts[0];
  const commands = parts.slice(1).map((chunk) => {
    const title = chunk.match(/<h2 id="([^"]+)">([\s\S]*?)<\/h2>/);
    const id = title?.[1] ?? "";
    const name = title?.[2].replace(/<[^>]+>/g, "") ?? "";
    const raw = chunk.match(/<p>([\s\S]*?)<\/p>/)?.[1].replace(/<[^>]+>/g, "") ?? "";
    const blurb = raw.split(/(?<=\.)\s/)[0] ?? raw;
    return { id, name, blurb, chunk };
  });
  const grid = commands
    .map((c) => `<a class="ci-tile" href="#${c.id}"><code>${c.name}</code><span>${c.blurb}</span></a>`)
    .join("");
  const cards = commands.map((c) => `<section class="dcmd">${c.chunk}</section>`).join("");
  const callout = `<div class="callout"><i class="co-ico" aria-hidden="true">i</i><div><b class="lbl">Host</b><p>Commands that talk to Lorx find the host from <code>--host</code>, else <code>LORX_HOST</code>, else the host you signed in to, else <code>git.lorx.space</code>.</p></div></div>`;
  return `${lead}${callout}<div class="ci-grid" aria-label="Commands">${grid}</div>${cards}`;
}
