// Syntax highlighting on the server, in the design's own token classes (dash-app.css: .tk-k keyword,
// .tk-s string, .tk-c comment, .tk-n number, .tk-f function). highlight.js tokenises; its
// classes are mapped onto those, and its HTML is split into lines with every open span closed
// at the end of a line and reopened on the next, so each line renders in its own table row.
import "server-only";
import hljs from "highlight.js";

/** highlight.js scope -> the design's token class. Scopes not listed render plain. */
const TK: Record<string, string> = {
  keyword: "tk-k",
  built_in: "tk-k",
  type: "tk-k",
  literal: "tk-k",
  meta: "tk-c",
  section: "tk-k",
  selector: "tk-k",
  "selector-tag": "tk-k",
  attr: "tk-k",
  attribute: "tk-k",
  name: "tk-k",
  tag: "tk-k",
  string: "tk-s",
  regexp: "tk-s",
  symbol: "tk-s",
  char: "tk-s",
  "template-variable": "tk-s",
  addition: "tk-s",
  comment: "tk-c",
  quote: "tk-c",
  doctag: "tk-c",
  deletion: "tk-c",
  number: "tk-n",
  variable: "tk-n",
  title: "tk-f",
  "title.function": "tk-f",
  "title.class": "tk-f",
  "title.function.invoke": "tk-f",
};

function tkClass(hljsClass: string): string {
  // "hljs-title function_" -> "title.function"; "hljs-keyword" -> "keyword"
  const [first, ...rest] = hljsClass.split(/\s+/);
  const base = first.replace(/^hljs-/, "");
  const full = [base, ...rest.map((r) => r.replace(/_+$/, ""))].join(".");
  return TK[full] ?? TK[base] ?? "";
}

/** Languages the API names (Linguist-style, e.g. "Rust", "TypeScript") and file names -> highlight.js. */
const BY_NAME: Record<string, string> = {
  "c++": "cpp",
  "c#": "csharp",
  "objective-c": "objectivec",
  shell: "bash",
  "shell script": "bash",
  "vim script": "vim",
  "git config": "ini",
  "ignore list": "bash",
  dockerfile: "dockerfile",
  "html+erb": "erb",
  jsonc: "json",
  "json with comments": "json",
  tsx: "typescript",
  jsx: "javascript",
  svelte: "xml",
  vue: "xml",
  mdx: "markdown",
  "protocol buffer": "protobuf",
  hcl: "ini",
  terraform: "ini",
};
const BY_FILE: Record<string, string> = {
  dockerfile: "dockerfile",
  makefile: "makefile",
  "cargo.lock": "toml",
  "bun.lock": "json",
  ".gitignore": "bash",
  ".dockerignore": "bash",
  ".env": "bash",
  caddyfile: "nginx",
};

/** The highlight.js language for a file, or undefined for plain text. */
export function languageFor(path: string, apiLanguage?: string | null): string | undefined {
  const name = path.split("/").pop()?.toLowerCase() ?? "";
  if (BY_FILE[name]) return BY_FILE[name];
  if (apiLanguage) {
    const l = apiLanguage.toLowerCase();
    const mapped = BY_NAME[l] ?? l.replace(/\s+/g, "");
    if (hljs.getLanguage(mapped)) return mapped;
  }
  const ext = name.includes(".") ? name.split(".").pop()! : "";
  if (ext === "tsx") return "typescript";
  if (ext === "jsx" || ext === "mjs" || ext === "cjs") return "javascript";
  if (ext && hljs.getLanguage(ext)) return ext;
  return undefined;
}

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** Above this, highlighting costs more than it gives; the file renders plain. */
const MAX_HIGHLIGHT_BYTES = 512 * 1024;

/**
 * `text` as one HTML string per line, highlighted when the language is known. Every string is
 * safe to set as innerHTML: text is escaped by highlight.js (or here), and the only markup is
 * `<span class="tk-…">`.
 */
export function highlightLines(text: string, language: string | undefined): string[] {
  const lines = text.split("\n");
  if (!language || text.length > MAX_HIGHLIGHT_BYTES || !hljs.getLanguage(language)) return lines.map(esc);
  let html: string;
  try {
    html = hljs.highlight(text, { language, ignoreIllegals: true }).value;
  } catch {
    return lines.map(esc);
  }
  const out: string[] = [];
  const open: string[] = []; // mapped classes of the spans open at this point
  let line = "";
  // Tokens: an opening span, a closing span, or text (already escaped by highlight.js).
  const re = /<span class="([^"]*)">|<\/span>|([^<]+)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(html))) {
    if (m[1] !== undefined) {
      const cls = tkClass(m[1]);
      open.push(cls);
      line += `<span${cls ? ` class="${cls}"` : ""}>`;
    } else if (m[0] === "</span>") {
      open.pop();
      line += "</span>";
    } else {
      const parts = m[2].split("\n");
      parts.forEach((p, i) => {
        if (i > 0) {
          out.push(line + "</span>".repeat(open.length));
          line = open.map((c) => `<span${c ? ` class="${c}"` : ""}>`).join("");
        }
        line += p;
      });
    }
  }
  out.push(line + "</span>".repeat(open.length));
  return out;
}
