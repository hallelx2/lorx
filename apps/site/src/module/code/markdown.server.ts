// README rendering on the server: GitHub-flavoured markdown (marked), fenced code highlighted in
// the design's token classes with a copy button, GitHub's alerts and task lists, relative links and images resolved against the repository, and
// the result sanitised (sanitize-html) so a README can never run script or restyle the app.
import "server-only";
import { Marked, type Token, type Tokens } from "marked";
import sanitizeHtml from "sanitize-html";
import { blobPath, treePath } from "@/lib/paths";
import { highlightLines, languageFor } from "./highlight.server";

export type ReadmeContext = { owner: string; repo: string; ref: string; /** the README's own path */ path: string };

/** GitHub's heading anchor: lower case, punctuation dropped, spaces to hyphens. */
function slug(text: string): string {
  return text
    .toLowerCase()
    .replace(/<[^>]*>/g, "")
    .replace(/[^\p{L}\p{N}\s_-]/gu, "")
    .trim()
    .replace(/\s+/g, "-");
}

/** Resolves `href` relative to the directory holding `from`, inside the repository. */
function resolveInRepo(from: string, href: string): string {
  const base = from.split("/").slice(0, -1);
  const parts = href.startsWith("/") ? [] : base;
  for (const p of href.replace(/^\/+/, "").split("/")) {
    if (p === "" || p === ".") continue;
    if (p === "..") parts.pop();
    else parts.push(p);
  }
  return parts.join("/");
}

/** decodeURI, keeping a malformed %-escape as written: one bad link must not fail the page. */
function safeDecodeURI(u: string): string {
  try {
    return decodeURI(u);
  } catch {
    return u;
  }
}

const isExternal = (u: string) => /^[a-z][a-z0-9+.-]*:/i.test(u) || u.startsWith("//");

function rawUrl(ctx: ReadmeContext, path: string): string {
  return `/api/v1/repos/${encodeURIComponent(ctx.owner)}/${encodeURIComponent(ctx.repo)}/raw?ref=${encodeURIComponent(ctx.ref)}&path=${encodeURIComponent(path)}`;
}

export type TocEntry = { id: string; text: string; depth: number };
export type Rendered = { html: string; toc: TocEntry[]; minutes: number };

const esc = (t: string) => t.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const plain = (html: string) =>
  html
    .replace(/<[^>]*>/g, "")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&amp;/g, "&");

const ico = (d: string) => `<svg class="ico" viewBox="0 0 16 16" aria-hidden="true">${d}</svg>`;
const COPY = ico('<rect x="5.5" y="5.5" width="8" height="8" rx="1"/><path d="M10.5 5.5v-2a1 1 0 0 0-1-1h-6a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2"/>');
const INFO = '<circle cx="8" cy="8" r="5.6"/><path d="M8 7.4v3.4M8 5.2h.01"/>';
const WARN = '<path d="M8 2.5 14 13H2ZM8 6.5v3M8 11.2h.01"/>';

/** GitHub's alerts (`> [!NOTE]`), each with the design's callout. */
const ALERTS: Record<string, [cls: string, title: string, icon: string]> = {
  NOTE: ["note", "Note", ico(INFO)],
  TIP: ["tip", "Tip", ico('<path d="M6 11.5h4M6.5 13.5h3M8 2.5a4 4 0 0 0-2.4 7.2c.3.3.4.8.4 1.3h4c0-.5.1-1 .4-1.3A4 4 0 0 0 8 2.5Z"/>')],
  IMPORTANT: ["important", "Important", ico('<path d="M8 1.8 13 3.8v4c0 3-2.2 5.3-5 6.4-2.8-1.1-5-3.4-5-6.4v-4Z"/>')],
  WARNING: ["warn", "Warning", ico(WARN)],
  CAUTION: ["caution", "Caution", ico(WARN)],
};
const ALERT = /^\s*\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\][^\S\n]*(?:\n|$)/i;

const isImageOnly = (t: Token): boolean =>
  t.type === "image" || (t.type === "link" && !!t.tokens?.length && t.tokens.every(isImageOnly)) || t.type === "br" || (t.type === "text" && !t.raw.trim());
/** A paragraph of nothing but images: a row of badges. */
const isBadges = (t: Token) => t.type === "paragraph" && !!t.tokens?.length && t.tokens.every(isImageOnly);

export function renderMarkdown(text: string, ctx: ReadmeContext): Rendered {
  const seen = new Map<string, number>();
  const toc: TocEntry[] = [];
  // The copy button and the icons are ours, not the README's: each leaves a mark no README can
  // guess, and is put in only after everything the README wrote has been sanitised.
  const mark = `lorx-${crypto.randomUUID()}`;
  const ours: string[] = [];
  const own = (html: string) => `${mark}:${ours.push(html) - 1};`;

  const md = new Marked({ gfm: true, breaks: false });
  md.use({
    renderer: {
      heading({ tokens, depth }: Tokens.Heading) {
        const inner = this.parser.parseInline(tokens);
        let id = slug(inner) || "section";
        const n = seen.get(id) ?? 0;
        seen.set(id, n + 1);
        if (n) id = `${id}-${n}`;
        toc.push({ id, text: plain(inner), depth });
        return `<h${depth} id="${id}">${inner}</h${depth}>\n`;
      },
      code({ text: code, lang }: Tokens.Code) {
        const name = lang?.split(/\s/)[0] ?? "";
        const language = name ? languageFor(`x.${name}`, name) : undefined;
        const lines = highlightLines(code, language).map((l) => `<span class="cl">${l || " "}</span>`);
        return `<div class="cb">${own(
          `<div class="cb-top"><span class="cb-t">${esc(name || "text")}</span><button type="button" class="cb-cp" data-copy="${esc(code)}" data-copy-msg="Copied.">${COPY}Copy</button></div>`,
        )}<pre class="cb-body"><code>${lines.join("")}</code></pre></div>\n`;
      },
      blockquote({ tokens }: Tokens.Blockquote) {
        const first = tokens[0];
        const m = first?.type === "paragraph" ? ALERT.exec(first.raw) : null;
        if (!m) return `<blockquote>${this.parser.parse(tokens)}</blockquote>\n`;
        const [cls, title, icon] = ALERTS[m[1].toUpperCase()];
        const rest = first.raw.slice(m[0].length);
        const body = [...(rest.trim() ? md.lexer(rest) : []), ...tokens.slice(1)];
        return `<div class="co co-${cls}"><span class="co-i">${own(icon)}</span><div><p class="co-t">${title}</p>${this.parser.parse(body)}</div></div>\n`;
      },
      list(token: Tokens.List) {
        const tag = token.ordered ? "ol" : "ul";
        const start = token.ordered && token.start !== 1 && token.start !== "" ? ` start="${token.start}"` : "";
        const tasks = token.items.length > 0 && token.items.every((i) => i.task);
        const items = token.items.map((i) => {
          if (!tasks) return this.listitem(i);
          // The box is drawn, so the item says its state in words too.
          const body = this.parser.parse(i.tokens.filter((t) => t.type !== "checkbox"));
          return `<li class="${i.checked ? "done" : "todo"}">${own(`<i role="img" aria-label="${i.checked ? "Done" : "To do"}"></i>`)}${body}</li>\n`;
        });
        return `<${tag}${start}${tasks ? ' class="tasks"' : ""}>\n${items.join("")}</${tag}>\n`;
      },
      table(token: Tokens.Table) {
        const cell = (c: Tokens.TableCell, t: "th" | "td") => `<${t}${c.align ? ` align="${c.align}"` : ""}>${this.parser.parseInline(c.tokens)}</${t}>`;
        const head = token.header.map((c) => cell(c, "th")).join("");
        const rows = token.rows.map((r) => `<tr>${r.map((c) => cell(c, "td")).join("")}</tr>`).join("\n");
        return `<div class="rt-w"><table class="rt"><thead><tr>${head}</tr></thead><tbody>${rows}</tbody></table></div>\n`;
      },
      paragraph(token: Tokens.Paragraph) {
        return `<p${isBadges(token) ? ' class="badge-p"' : ""}>${this.parser.parseInline(token.tokens)}</p>\n`;
      },
    },
  });

  // A README that opens with its title gets the design's opening block: the title, then the
  // paragraphs and badges before anything else begins.
  const tokens = md.lexer(text);
  const visible = (t: Token) => t.type !== "space";
  const h = tokens.findIndex(visible);
  let html: string;
  if (h >= 0 && tokens[h].type === "heading" && (tokens[h] as Tokens.Heading).depth === 1) {
    let end = h + 1;
    let paragraphs = 0;
    for (; end < tokens.length; end++) {
      const t = tokens[end];
      if (t.type === "space") continue;
      if (t.type !== "paragraph") break;
      if (!isBadges(t) && ++paragraphs > 2) break;
    }
    html = `<div class="rd-hero">${md.parser(tokens.slice(0, end))}</div>${md.parser(tokens.slice(end))}`;
  } else html = md.parser(tokens);

  const clean = sanitize(html, ctx);
  return {
    html: clean.replace(new RegExp(`${mark}:(\\d+);`, "g"), (_, i) => ours[Number(i)] ?? ""),
    toc: toc.filter((t) => t.depth === 2 || t.depth === 3),
    minutes: Math.max(1, Math.round(text.split(/\s+/).length / 220)),
  };
}

function sanitize(html: string, ctx: ReadmeContext): string {
  return sanitizeHtml(html, {
    allowedTags: [
      ...sanitizeHtml.defaults.allowedTags,
      "img",
      "h1",
      "h2",
      "del",
      "ins",
      "details",
      "summary",
      "input",
      "picture",
      "source",
      "kbd",
      "sub",
      "sup",
    ],
    allowedAttributes: {
      a: ["href", "title", "id", "name"],
      img: ["src", "alt", "title", "width", "height", "align"],
      source: ["srcset", "media"],
      span: ["class"],
      code: ["class"],
      // Task-list checkboxes only: never a text or password field inside a README.
      input: [{ name: "type", multiple: false, values: ["checkbox"] }, "checked", "disabled"],
      h1: ["id"],
      h2: ["id"],
      h3: ["id"],
      h4: ["id"],
      h5: ["id"],
      h6: ["id"],
      td: ["align"],
      th: ["align"],
      p: ["align", "class"],
      div: ["align", "class"],
      ul: ["class"],
      ol: ["start", "class"],
      li: ["class"],
      table: ["class"],
      pre: ["class"],
      details: ["open"],
    },
    allowedClasses: {
      span: ["tk-k", "tk-s", "tk-c", "tk-n", "tk-f", "cl", "co-i"],
      div: ["rd-hero", "cb", "rt-w", "co", "co-note", "co-tip", "co-important", "co-warn", "co-caution"],
      p: ["co-t", "badge-p"],
      ul: ["tasks"],
      ol: ["tasks"],
      li: ["done", "todo"],
      table: ["rt"],
      pre: ["cb-body"],
    },
    allowedSchemes: ["http", "https", "mailto"],
    allowedSchemesByTag: { img: ["http", "https"] },
    transformTags: {
      a: (tag, attribs) => {
        const href = attribs.href ?? "";
        if (!href || href.startsWith("#") || isExternal(href)) {
          return { tagName: "a", attribs: isExternal(href) ? { ...attribs, rel: "noopener noreferrer nofollow" } : attribs };
        }
        const [p, hash] = href.split("#");
        const target = resolveInRepo(ctx.path, safeDecodeURI(p));
        const to = p.endsWith("/") || !target.split("/").pop()?.includes(".") ? treePath(ctx.owner, ctx.repo, ctx.ref, target) : blobPath(ctx.owner, ctx.repo, ctx.ref, target);
        return { tagName: "a", attribs: { ...attribs, href: to + (hash ? `#${hash}` : "") } };
      },
      img: (tag, attribs) => {
        const src = attribs.src ?? "";
        if (!src || isExternal(src)) return { tagName: "img", attribs };
        // The server hands a repository's SVG out as text, since one can carry script: say what the
        // picture is rather than show a broken one.
        if (/\.svg(?:[?#]|$)/i.test(src)) return { tagName: "span", attribs: {}, text: attribs.alt || src.split("/").pop()! };
        return { tagName: "img", attribs: { ...attribs, src: rawUrl(ctx, resolveInRepo(ctx.path, safeDecodeURI(src))) } };
      },
      input: (tag, attribs) => ({ tagName: "input", attribs: attribs.type === "checkbox" ? { type: "checkbox", disabled: "", ...(attribs.checked !== undefined ? { checked: "" } : {}) } : {} }),
    },
    // An <input> that is not a task-list checkbox is dropped entirely.
    exclusiveFilter: (frame) => frame.tag === "input" && frame.attribs.type !== "checkbox",
  });
}
