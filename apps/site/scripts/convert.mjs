// Converts the design handoff in design-source/site/*.html into Next.js views.
//
// The handoff is the source of truth for markup and page CSS. Re-run after the
// design changes: `bun run convert`. Generated files carry a header saying so;
// edit the design, not the output. Interactions live in hand-written modules
// under src/module/site/behaviors/ and are not generated.
import { readFileSync, writeFileSync, mkdirSync, readdirSync } from "node:fs";
import { join, basename } from "node:path";
import { parseDocument } from "htmlparser2";

const ROOT = new URL("..", import.meta.url).pathname;
const SRC = join(ROOT, "design-source/site");
const VIEWS = join(ROOT, "src/module/site/views");
const STYLES = join(ROOT, "src/module/site/styles");
mkdirSync(VIEWS, { recursive: true });
mkdirSync(STYLES, { recursive: true });

// The app dashboard is ported into apps/web, not the marketing site.
const SKIP = new Set(["dashboard"]);

const PAGES = {
  index: { name: "Home", route: "/" },
  product: { name: "Product", route: "/product" },
  pricing: { name: "Pricing", route: "/pricing" },
  docs: { name: "Docs", route: "/docs" },
  about: { name: "About", route: "/about" },
  company: { name: "Company", route: "/company" },
  register: { name: "Register", route: "/register" },
};

// Inline handlers in the handoff, rewritten as data attributes that
// behaviors/site.ts handles. Unknown handlers fail the conversion.
const HANDLERS = [
  [/^lorxToast\('([^']*)'\)$/, (m) => ({ "data-toast": m[1] })],
  [
    /^const on=this\.getAttribute\('aria-checked'\)!=='true';this\.setAttribute\('aria-checked',on\);lorxToast\(on\?'([^']*)':'([^']*)'\)$/,
    (m) => ({ "data-action": "toggle-checked", "data-toast-on": m[1], "data-toast-off": m[2] }),
  ],
  [
    /^this\.closest\('\.approve'\)\.dataset\.state='approved';lorxToast\('([^']*)'\)$/,
    (m) => ({ "data-action": "approve", "data-toast": m[1] }),
  ],
];

const RENAME = {
  class: "className", for: "htmlFor", tabindex: "tabIndex", readonly: "readOnly",
  maxlength: "maxLength", minlength: "minLength", autocomplete: "autoComplete",
  autofocus: "autoFocus", novalidate: "noValidate", colspan: "colSpan", rowspan: "rowSpan",
  spellcheck: "spellCheck", contenteditable: "contentEditable", crossorigin: "crossOrigin",
  srcset: "srcSet", enterkeyhint: "enterKeyHint", inputmode: "inputMode", datetime: "dateTime",
  "xlink:href": "xlinkHref", "xml:space": "xmlSpace", "accept-charset": "acceptCharset",
  "http-equiv": "httpEquiv", allowfullscreen: "allowFullScreen", frameborder: "frameBorder",
};
const BOOLEAN = new Set([
  "hidden", "disabled", "required", "checked", "selected", "multiple", "open", "autofocus",
  "novalidate", "readonly", "playsinline", "muted", "loop", "autoplay", "controls", "defer", "async",
]);
const VOID = new Set(["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"]);
const NO_WHITESPACE_CHILDREN = new Set(["table", "thead", "tbody", "tfoot", "tr", "colgroup", "select"]);
const PRESERVE = new Set(["pre", "textarea"]);

const camel = (s) => s.replace(/-([a-z])/g, (_, c) => c.toUpperCase());
const str = (s) => JSON.stringify(s);

function rewriteUrl(url) {
  if (/^(https?:|mailto:|tel:|#|data:|\/)/.test(url)) return url;
  if (url.startsWith("../assets/")) return url.replace("../assets/", "/assets/");
  if (url.startsWith("../brand-spec.md")) return "/brand-spec.md";
  if (url.startsWith("press/")) return "/" + url;
  const m = url.match(/^([a-z-]+)\.html([?#].*)?$/);
  if (m) {
    const page = PAGES[m[1]];
    if (!page) throw new Error(`link to unknown page ${url}`);
    return page.route + (m[2] ?? "");
  }
  throw new Error(`unhandled url ${url}`);
}

function styleObject(css) {
  const parts = css.split(";").map((d) => d.trim()).filter(Boolean).map((d) => {
    const i = d.indexOf(":");
    const k = d.slice(0, i).trim(), v = d.slice(i + 1).trim();
    const key = k.startsWith("--") ? str(k) : camel(k.startsWith("-ms-") ? k.slice(1) : k);
    return `${key}: ${str(v)}`;
  });
  return `{{ ${parts.join(", ")} } as React.CSSProperties}`;
}

function attrs(el, ctx) {
  const out = [];
  const a = { ...el.attribs };
  delete a["data-od-id"];
  if (a.onclick) {
    const code = a.onclick;
    delete a.onclick;
    const h = HANDLERS.find(([re]) => re.test(code));
    if (!h) throw new Error(`unhandled onclick: ${code}`);
    Object.assign(a, h[1](code.match(h[0])));
  }
  for (const k of Object.keys(a)) if (/^on[a-z]+$/.test(k)) throw new Error(`unhandled ${k} on <${el.name}>`);
  if (el.name === "select") {
    const sel = findAll(el, (n) => n.name === "option" && "selected" in n.attribs)[0];
    if (sel) a.__defaultValue = sel.attribs.value ?? text(sel);
  }
  for (const [k, v] of Object.entries(a)) {
    if (k === "__defaultValue") { out.push(`defaultValue=${str(v)}`); continue; }
    if (el.name === "option" && k === "selected") continue;
    if (k === "style") { out.push(`style=${styleObject(v)}`); continue; }
    if ((k === "href" || k === "src" || k === "action") && el.name !== "use") {
      out.push(`${k}=${str(rewriteUrl(v))}`);
      continue;
    }
    if (el.name === "input" && k === "checked") { out.push("defaultChecked"); continue; }
    if (el.name === "input" && k === "value" && !["radio", "checkbox", "submit", "button", "hidden"].includes(a.type)) {
      out.push(`defaultValue=${str(v)}`);
      continue;
    }
    let name = RENAME[k] ?? (k.startsWith("data-") || k.startsWith("aria-") ? k : k.includes("-") || k.includes(":") ? camel(k.replace(":", "-")) : k);
    if (BOOLEAN.has(k) && (v === "" || v === k)) { out.push(name); continue; }
    if (["tabindex", "maxlength", "minlength", "colspan", "rowspan", "size", "cols", "rows", "span", "start"].includes(k)) { out.push(`${name}={${Number(v)}}`); continue; }
    out.push(`${name}=${str(v)}`);
  }
  return out.length ? " " + out.join(" ") : "";
}

function findAll(node, pred, acc = []) {
  for (const c of node.children ?? []) {
    if ((c.type === "tag" || c.type === "style" || c.type === "script") && pred(c)) acc.push(c);
    findAll(c, pred, acc);
  }
  return acc;
}
const text = (n) => (n.type === "text" ? n.data : (n.children ?? []).map(text).join(""));

function isInternal(href) {
  return href.startsWith("/") && !/\.(svg|md|png|jpg|pdf)$/.test(href.split(/[?#]/)[0]);
}

function jsx(node, indent, parent) {
  const pad = "  ".repeat(indent);
  if (node.type === "comment") return "";
  if (node.type === "text") {
    if (!node.data.trim()) {
      if (NO_WHITESPACE_CHILDREN.has(parent?.name)) return "";
      return `${pad}{${str(node.data)}}\n`;
    }
    return `${pad}{${str(node.data)}}\n`;
  }
  if (node.type === "script" || node.type === "style") throw new Error(`unexpected <${node.name}> in body`);
  if (node.type !== "tag") return "";
  if (node.name === "textarea") {
    const a = attrs(node);
    const t = text(node);
    return `${pad}<textarea${a}${t ? ` defaultValue=${str(t)}` : ""} />\n`;
  }
  let tag = node.name;
  if (tag === "a" && node.attribs.href && isInternal(rewriteUrl(node.attribs.href))) tag = "Link";
  const a = attrs(node);
  if (VOID.has(node.name)) return `${pad}<${tag}${a} />\n`;
  const kids = (node.children ?? []).map((c) => jsx(c, indent + 1, node)).join("");
  if (!kids.trim()) return `${pad}<${tag}${a}></${tag}>\n`;
  return `${pad}<${tag}${a}>\n${kids}${pad}</${tag}>\n`;
}

const PAGE_SCRIPTS = join(ROOT, "src/module/site/behaviors/pages");
const COMPONENTS = join(ROOT, "src/module/site/components");
mkdirSync(PAGE_SCRIPTS, { recursive: true });

const escapeTemplate = (s) => s.replace(/\\/g, "\\\\").replace(/`/g, "\\`").replace(/\$\{/g, "\\${");

const banner = (file) => `// GENERATED by scripts/convert.mjs from design-source/site/${file}. Do not edit by hand.\n`;

for (const file of readdirSync(SRC).filter((f) => f.endsWith(".html"))) {
  const key = basename(file, ".html");
  if (SKIP.has(key)) continue;
  const page = PAGES[key];
  if (!page) throw new Error(`no route for ${file}`);
  const doc = parseDocument(readFileSync(join(SRC, file), "utf8"), {
    lowerCaseAttributeNames: false,
    lowerCaseTags: false,
    recognizeSelfClosing: true,
  });
  const html = findAll(doc, (n) => n.name === "html")[0];
  const head = findAll(html, (n) => n.name === "head")[0];
  const body = findAll(html, (n) => n.name === "body")[0];

  const title = text(findAll(head, (n) => n.name === "title")[0]);
  const description = findAll(head, (n) => n.name === "meta" && n.attribs.name === "description")[0]?.attribs.content ?? "";
  const css = findAll(head, (n) => n.name === "style").map(text).join("\n");

  const content = (body.children ?? []).filter((n) => {
    if (n.type !== "tag") return false;
    if (n.attribs["data-slot"]) return false;
    return true;
  });
  const usesLink = content.some((n) => jsx(n, 0).includes("<Link"));

  writeFileSync(
    join(STYLES, `${key}.ts`),
    `${banner(file)}const css = String.raw\`${escapeTemplate(css)}\`;\nexport default css;\n`,
  );

  const out = `${banner(file)}${usesLink ? 'import Link from "next/link";\n' : ""}import css from "../styles/${key}";
import { PageBehaviors } from "../behaviors/PageBehaviors";

export const ${page.name.toLowerCase()}Meta = { title: ${str(title)}, description: ${str(description)} };

export function ${page.name}View() {
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css }} />
${content.map((n) => jsx(n, 3)).join("")}      <PageBehaviors page=${str(key === "index" ? "home" : key)} />
    </>
  );
}
`;
  writeFileSync(join(VIEWS, `${page.name}View.tsx`), out);
  console.log(`${file} -> ${page.name}View.tsx (${content.length} top-level nodes, ${css.length} bytes css)`);
}

// Page scripts: each inline <script> becomes an init function. Listeners are
// tracked and removed by PageBehaviors on navigation, so no cleanup code is needed here.
const inits = [];
for (const file of readdirSync(SRC).filter((f) => f.endsWith(".html"))) {
  const key = basename(file, ".html");
  if (SKIP.has(key)) continue;
  const doc = parseDocument(readFileSync(join(SRC, file), "utf8"), { lowerCaseAttributeNames: false, lowerCaseTags: false });
  const scripts = findAll(doc, (n) => n.name === "script" && !n.attribs.src)
    .map(text)
    .filter((code) => !code.includes('localStorage.getItem("lorx-theme")'));
  const name = key === "index" ? "home" : key;
  if (!scripts.length) continue;
  const body = scripts.map((code) => `  {\n${code.replace(/^/gm, "  ")}\n  }`).join("\n");
  writeFileSync(
    join(PAGE_SCRIPTS, `${name}.js`),
    `${banner(file)}/* global LorxTerm, lorxToast, lorxValidate */\nexport default function init() {\n${body}\n}\n`,
  );
  inits.push(name);
}
writeFileSync(
  join(PAGE_SCRIPTS, "index.ts"),
  `// GENERATED by scripts/convert.mjs. Do not edit by hand.\n${inits.map((n) => `import ${n} from "./${n}.js";`).join("\n")}\n\nexport const pageInits: Record<string, () => void> = { ${inits.join(", ")} };\n`,
);

// Icon sprite and brand mark, lifted from the shared script so they stay in sync with the design.
const shared = readFileSync(join(SRC, "js/lorx.js"), "utf8");
const sprite = shared.match(/const sprite = `([\s\S]*?)`;/)[1];
const mark = shared.match(/const mark = `([\s\S]*?)`;/)[1];
writeFileSync(
  join(COMPONENTS, "IconSprite.tsx"),
  `// GENERATED by scripts/convert.mjs from design-source/site/js/lorx.js. Do not edit by hand.\nconst sprite = String.raw\`${escapeTemplate(sprite)}\`;\n\nexport function IconSprite() {\n  return <div style={{ display: "contents" }} dangerouslySetInnerHTML={{ __html: sprite }} />;\n}\n`,
);
const markDoc = parseDocument(mark.trim(), { lowerCaseAttributeNames: false, lowerCaseTags: false, recognizeSelfClosing: true });
writeFileSync(
  join(COMPONENTS, "BrandMark.tsx"),
  `// GENERATED by scripts/convert.mjs from design-source/site/js/lorx.js. Do not edit by hand.\nexport function BrandMark() {\n  return (\n${markDoc.children.map((n) => jsx(n, 2)).join("")}  );\n}\n`,
);
console.log(`page scripts: ${inits.join(", ")}; sprite ${sprite.length} bytes`);
