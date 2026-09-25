// README rendering on the server: GitHub-flavoured markdown (marked), fenced code highlighted in
// the design's token classes, relative links and images resolved against the repository, and
// the result sanitised (sanitize-html) so a README can never run script or restyle the app.
import "server-only";
import { Marked, type Tokens } from "marked";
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

export function renderMarkdown(text: string, ctx: ReadmeContext): string {
  const seen = new Map<string, number>();
  const md = new Marked({ gfm: true, breaks: false });
  md.use({
    renderer: {
      heading({ tokens, depth }: Tokens.Heading) {
        const inner = this.parser.parseInline(tokens);
        let id = slug(inner) || "section";
        const n = seen.get(id) ?? 0;
        seen.set(id, n + 1);
        if (n) id = `${id}-${n}`;
        return `<h${depth} id="${id}">${inner}</h${depth}>\n`;
      },
      code({ text: code, lang }: Tokens.Code) {
        const language = lang ? languageFor(`x.${lang.split(/\s/)[0]}`, lang.split(/\s/)[0]) : undefined;
        return `<pre><code>${highlightLines(code, language).join("\n")}</code></pre>\n`;
      },
    },
  });
  const html = md.parse(text, { async: false }) as string;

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
      p: ["align"],
      div: ["align"],
      details: ["open"],
    },
    allowedClasses: { span: ["tk-k", "tk-s", "tk-c", "tk-n", "tk-f"] },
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
        return { tagName: "img", attribs: { ...attribs, src: rawUrl(ctx, resolveInRepo(ctx.path, safeDecodeURI(src))) } };
      },
      input: (tag, attribs) => ({ tagName: "input", attribs: attribs.type === "checkbox" ? { type: "checkbox", disabled: "", ...(attribs.checked !== undefined ? { checked: "" } : {}) } : {} }),
    },
    // An <input> that is not a task-list checkbox is dropped entirely.
    exclusiveFilter: (frame) => frame.tag === "input" && frame.attribs.type !== "checkbox",
  });
}
