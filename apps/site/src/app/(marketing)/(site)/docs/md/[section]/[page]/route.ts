// A docs page as Markdown (HAL-1715), reached as /docs/<section>/<page>.md: next.config.ts
// rewrites that to /docs/md/<section>/<page>, which is here (under /docs, so no new top-level
// name for sign-up to reserve). The title and description head it, as on the page.
import { ALL } from "@/module/docs/nav";
import { getDoc } from "@/module/docs/content.server";

export const dynamicParams = false;

export function generateStaticParams() {
  return ALL.map(([section, page]) => ({ section, page }));
}

export async function GET(_req: Request, { params }: { params: Promise<{ section: string; page: string }> }) {
  const { section, page } = await params;
  const doc = getDoc(section, page);
  if (!doc) return new Response("Not found\n", { status: 404 });
  const text = `# ${doc.title}\n\n${doc.description}\n\n${doc.markdown.trim()}\n`;
  return new Response(text, {
    headers: { "Content-Type": "text/markdown; charset=utf-8", "Cache-Control": "public, max-age=3600" },
  });
}
