// /llms.txt (HAL-1715): the docs for language models, one line per page with a link to its
// Markdown (llmstxt.org). Built at deploy time.
import { allDocs } from "@/module/docs/content.server";
import { SECTIONS } from "@/module/docs/nav";

export const dynamic = "force-static";

const ORIGIN = "https://lorx.space";
const DOCS = "https://docs.lorx.space";

export function GET() {
  const docs = allDocs();
  const lines = [
    "# Lorx",
    "",
    "> Lorx is a git host with fast CI and change requests. bit is its command line: it runs a repository's CI locally with the engine Lorx uses, and opens, reads and merges change requests. Repositories are plain git at https://git.lorx.space/<owner>/<repo>.git, and the HTTP API is at https://git.lorx.space/api/v1 (OpenAPI: https://git.lorx.space/api/v1/openapi.json).",
    "",
    `An agent skill for working on Lorx: ${ORIGIN}/skills/lorx/SKILL.md`,
    "",
  ];
  for (const s of SECTIONS) {
    lines.push(`## ${s.title}`, "");
    for (const d of docs.filter((d) => d.section === s.id)) {
      lines.push(`- [${d.title}](${DOCS}/${d.section}/${d.page}.md): ${d.description}`);
    }
    lines.push("");
  }
  return new Response(lines.join("\n"), {
    headers: { "Content-Type": "text/plain; charset=utf-8", "Cache-Control": "public, max-age=3600" },
  });
}
