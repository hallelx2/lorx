// The docs' Markdown (content/docs), read and rendered on the server at build time (HAL-1715).
// Headings get anchors for the page's contents, fenced code is highlighted like README code,
// and the result is sanitised as READMEs are: the content is ours, but the rule is the same.
import "server-only";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { Marked, type Tokens } from "marked";
import sanitizeHtml from "sanitize-html";
import { highlightLines } from "@/module/code/highlight.server";
import { ALL, SECTIONS, docPath } from "./nav";

export type Heading = { depth: number; id: string; text: string };
export type Doc = {
  section: string;
  page: string;
  title: string;
  description: string;
  /** The Markdown as written, frontmatter removed. */
  markdown: string;
  html: string;
  headings: Heading[];
};

const ROOT = join(process.cwd(), "content", "docs");

function slug(text: string): string {
  return text
    .toLowerCase()
    .replace(/<[^>]*>/g, "")
    .replace(/&[a-z]+;/g, "")
    .replace(/[^\p{L}\p{N}\s_-]/gu, "")
    .trim()
    .replace(/\s+/g, "-");
}

function frontmatter(raw: string): { meta: Record<string, string>; body: string } {
  const m = raw.match(/^---\n([\s\S]*?)\n---\n?/);
  if (!m) return { meta: {}, body: raw };
  const meta: Record<string, string> = {};
  for (const line of m[1].split("\n")) {
    const i = line.indexOf(":");
    if (i > 0) meta[line.slice(0, i).trim()] = line.slice(i + 1).trim();
  }
  return { meta, body: raw.slice(m[0].length) };
}

/** Heading text as plain text: tags dropped, the entities marked writes turned back. */
function plain(html: string): string {
  return html
    .replace(/<[^>]*>/g, "")
    .replace(/&#39;/g, "'")
    .replace(/&quot;/g, '"')
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&amp;/g, "&");
}

const LANG: Record<string, string> = { sh: "bash", shell: "bash", console: "bash", yml: "yaml", ps1: "powershell" };

function render(markdown: string): { html: string; headings: Heading[] } {
  const headings: Heading[] = [];
  const seen = new Map<string, number>();
  const md = new Marked({ gfm: true, breaks: false });
  md.use({
    renderer: {
      heading({ tokens, depth }: Tokens.Heading) {
        const inner = this.parser.parseInline(tokens);
        let id = slug(plain(inner)) || "section";
        const n = seen.get(id) ?? 0;
        seen.set(id, n + 1);
        if (n) id = `${id}-${n}`;
        if (depth === 2 || depth === 3) headings.push({ depth, id, text: plain(inner) });
        return `<h${depth} id="${id}">${inner}</h${depth}>\n`;
      },
      code({ text, lang }: Tokens.Code) {
        const language = lang ? (LANG[lang] ?? lang) : undefined;
        const lines = highlightLines(text, language === "text" ? undefined : language);
        const label = lang === "powershell" || lang === "ps1" ? "Windows (PowerShell)" : lang === "toml" ? "lorx.toml" : lang === "text" || !lang ? "Output" : "terminal";
        return `<div class="code"><div class="code-top"><span>${label}</span><button type="button" class="copy">Copy</button></div><pre><code>${lines.join("\n")}</code></pre></div>\n`;
      },
      link({ href, title, tokens }: Tokens.Link) {
        const inner = this.parser.parseInline(tokens);
        const external = /^[a-z][a-z0-9+.-]*:/i.test(href) && !href.startsWith("https://lorx.space");
        const t = title ? ` title="${title}"` : "";
        return external ? `<a href="${href}"${t} rel="noopener noreferrer" target="_blank">${inner}</a>` : `<a href="${href}"${t}>${inner}</a>`;
      },
    },
  });
  const html = sanitizeHtml(md.parse(markdown) as string, {
    allowedTags: sanitizeHtml.defaults.allowedTags.concat(["h1", "h2", "h3", "h4", "span", "div", "pre", "code", "table", "thead", "tbody", "tr", "th", "td", "button"]),
    allowedAttributes: {
      a: ["href", "title", "rel", "target", "class", "aria-hidden", "tabindex"],
      h2: ["id"],
      h3: ["id"],
      h4: ["id"],
      span: ["class"],
      div: ["class"],
      code: ["class"],
      button: ["type", "class"],
      th: ["align"],
      td: ["align"],
    },
  });
  return { html, headings };
}

const cache = new Map<string, Doc>();

export function getDoc(section: string, page: string): Doc | null {
  if (!ALL.some(([s, p]) => s === section && p === page)) return null;
  const key = `${section}/${page}`;
  const hit = cache.get(key);
  if (hit) return hit;
  const raw = readFileSync(join(ROOT, section, `${page}.md`), "utf8");
  const { meta, body } = frontmatter(raw);
  const { html, headings } = render(body);
  const doc = { section, page, title: meta.title ?? page, description: meta.description ?? "", markdown: body, html, headings };
  cache.set(key, doc);
  return doc;
}

export function allDocs(): Doc[] {
  return ALL.map(([s, p]) => getDoc(s, p)).filter((d): d is Doc => d !== null);
}

/** What the docs search looks through: each page's title, description, section and headings. */
export type SearchEntry = { href: string; title: string; description: string; section: string; words: string };

export function searchIndex(): SearchEntry[] {
  return allDocs().map((d) => ({
    href: docPath(d.section, d.page),
    title: d.title,
    description: d.description,
    section: SECTIONS.find((s) => s.id === d.section)?.title ?? d.section,
    words: [d.title, d.description, ...d.headings.map((h) => h.text), d.markdown.replace(/[`#*|>\-\[\]()]/g, " ")].join(" ").replace(/\s+/g, " ").slice(0, 4000),
  }));
}

/** The page before and after, in reading order. */
export function neighbours(section: string, page: string): { prev: Doc | null; next: Doc | null } {
  const i = ALL.findIndex(([s, p]) => s === section && p === page);
  const at = (j: number) => (j >= 0 && j < ALL.length ? getDoc(ALL[j][0], ALL[j][1]) : null);
  return { prev: at(i - 1), next: at(i + 1) };
}
