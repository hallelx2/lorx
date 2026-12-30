#!/usr/bin/env node
// One-shot converter: approved static mockup HTML -> JSX fragments.
// Not used at runtime. The mockup archive itself is not committed.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { parseDocument } from "htmlparser2";
import { join } from "node:path";

const SRC = process.argv[2] || "/tmp/lorx-v8";
const OUT = process.argv[3] || new URL("../src/module/public/generated", import.meta.url).pathname;

const VOID = new Set(["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"]);
const BOOL = new Set(["hidden", "checked", "disabled", "required", "open", "selected", "multiple", "readonly", "autofocus", "autoplay", "controls", "loop", "muted", "default", "reversed", "scoped", "async", "defer", "nomodule", "novalidate", "formnovalidate", "itemscope", "allowfullscreen", "inert"]);
const ATTR = {
  class: "className",
  for: "htmlFor",
  tabindex: "tabIndex",
  readonly: "readOnly",
  maxlength: "maxLength",
  minlength: "minLength",
  autocomplete: "autoComplete",
  autofocus: "autoFocus",
  autoplay: "autoPlay",
  colspan: "colSpan",
  rowspan: "rowSpan",
  crossorigin: "crossOrigin",
  datetime: "dateTime",
  enctype: "encType",
  formaction: "formAction",
  novalidate: "noValidate",
  spellcheck: "spellCheck",
  srcset: "srcSet",
  usemap: "useMap",
  "accept-charset": "acceptCharset",
  "http-equiv": "httpEquiv",
  "stroke-width": "strokeWidth",
  "stroke-linecap": "strokeLinecap",
  "stroke-linejoin": "strokeLinejoin",
  "stroke-dasharray": "strokeDasharray",
  "stroke-dashoffset": "strokeDashoffset",
  "stroke-miterlimit": "strokeMiterlimit",
  "stroke-opacity": "strokeOpacity",
  "fill-opacity": "fillOpacity",
  "fill-rule": "fillRule",
  "clip-path": "clipPath",
  "clip-rule": "clipRule",
  "font-family": "fontFamily",
  "font-size": "fontSize",
  "font-weight": "fontWeight",
  "text-anchor": "textAnchor",
  "stop-color": "stopColor",
  "stop-opacity": "stopOpacity",
  "marker-end": "markerEnd",
  "marker-start": "markerStart",
  "marker-mid": "markerMid",
  "patternunits": "patternUnits",
  "patterntransform": "patternTransform",
  "patternUnits": "patternUnits",
  "patternTransform": "patternTransform",
  viewbox: "viewBox",
  preserveaspectratio: "preserveAspectRatio",
  "vector-effect": "vectorEffect",
  "gradientunits": "gradientUnits",
  "gradienttransform": "gradientTransform",
};

function rewriteHref(href) {
  if (!href) return href;
  const map = [
    [/^(\.\.\/)*index\.html/, "/"],
    [/^(\.\.\/)*product\.html/, "/product"],
    [/^(\.\.\/)*benchmarks\.html/, "/benchmarks"],
    [/^(\.\.\/)*bit\.html/, "/bit"],
    [/^(\.\.\/)*pricing\.html/, "/pricing"],
    [/^(\.\.\/)*about\.html/, "/about"],
    [/^(\.\.\/)*changelog\.html/, "/changelog"],
    [/^(\.\.\/)*privacy\.html/, "/privacy"],
    [/^(\.\.\/)*terms\.html/, "/terms"],
    [/^(\.\.\/)*runners\.html/, "/runners"],
    [/^(\.\.\/)*integrations\.html/, "/integrations"],
    [/^(\.\.\/)*sign-in\.html/, "/sign-in"],
    [/^(\.\.\/)*sign-up\.html/, "/sign-up"],
    [/^(\.\.\/)*docs\/index\.html/, "/docs"],
    [/^(\.\.\/)*docs\/getting-started\.html/, "/docs/get-started/install"],
    [/^(\.\.\/)*docs\/workflows\.html/, "/docs/ci/workflows"],
    [/^(\.\.\/)*docs\/cli\.html/, "/docs/bit/reference"],
    [/^getting-started\.html/, "/docs/get-started/install"],
    [/^workflows\.html/, "/docs/ci/workflows"],
    [/^cli\.html/, "/docs/bit/reference"],
    [/^index\.html$/, "/docs"],
  ];
  let out = href;
  for (const [re, to] of map) {
    if (re.test(out)) {
      out = out.replace(re, to);
      break;
    }
  }
  // mockup hashes on getting-started
  out = out
    .replace("/docs/get-started/install#repo", "/docs/get-started/first-repository")
    .replace("/docs/get-started/install#connect", "/docs/get-started/connect")
    .replace("/docs/get-started/install#github", "/docs/get-started/move-from-github")
    .replace("/docs/get-started/install#run", "/docs/ci/run-locally")
    .replace("/docs/get-started/install#install", "/docs/get-started/install")
    .replace("/docs/get-started/install#signin", "/docs/get-started/install")
    .replace("/docs/ci/workflows#local", "/docs/ci/run-locally")
    .replace("/docs/index.html#agents", "/docs/agents/overview")
    .replace("/docs#agents", "/docs/agents/overview");
  if (out.startsWith("assets/")) out = "/site/" + out.slice("assets/".length);
  if (out.startsWith("../assets/")) out = "/site/" + out.slice("../assets/".length);
  return out;
}

function jsxAttrName(name) {
  if (ATTR[name]) return ATTR[name];
  if (name.startsWith("data-") || name.startsWith("aria-")) return name;
  if (name.includes("-") && !name.startsWith("data-")) {
    return name.replace(/-([a-z])/g, (_, c) => c.toUpperCase());
  }
  return name;
}

function styleToObj(style) {
  const obj = {};
  for (const part of style.split(";")) {
    const i = part.indexOf(":");
    if (i < 0) continue;
    const k = part.slice(0, i).trim();
    const v = part.slice(i + 1).trim();
    if (!k) continue;
    const key = k.replace(/-([a-z])/g, (_, c) => c.toUpperCase());
    obj[key] = v;
  }
  return obj;
}

function escapeText(t) {
  return t.replace(/\\/g, "\\\\").replace(/`/g, "\\`").replace(/\$\{/g, "\\${");
}

function render(node, indent) {
  if (node.type === "text") {
    const t = node.data;
    if (!t) return "";
    if (/^\s+$/.test(t) && t.includes("\n")) return "";
    return `${indent}{${JSON.stringify(t)}}`;
  }
  if (node.type === "comment") return "";
  if (node.type !== "tag" && node.type !== "script" && node.type !== "style") return "";
  const name = node.name;
  if (name === "script" || name === "style") return "";
  const kids = (node.children || []).map((c) => render(c, indent + "  ")).filter(Boolean);
  const attrs = [];
  for (const [raw, value] of Object.entries(node.attribs || {})) {
    const n = jsxAttrName(raw);
    if (raw === "href" || raw === "src") {
      const v = rewriteHref(value);
      attrs.push(`${n}=${JSON.stringify(v)}`);
      continue;
    }
    if (raw === "style") {
      attrs.push(`style={${JSON.stringify(styleToObj(value))}}`);
      continue;
    }
    if (BOOL.has(raw) && (value === "" || value === raw || value === "true")) {
      attrs.push(n === "checked" ? "defaultChecked" : n === "selected" ? "defaultChecked" : n);
      continue;
    }
    if (raw === "checked") {
      attrs.push("defaultChecked");
      continue;
    }
    attrs.push(`${n}=${JSON.stringify(value)}`);
  }
  const open = attrs.length ? `<${name} ${attrs.join(" ")}` : `<${name}`;
  if (VOID.has(name) || kids.length === 0) return `${indent}${open} />`;
  return `${indent}${open}>\n${kids.join("\n")}\n${indent}</${name}>`;
}

function extractMain(html) {
  const doc = parseDocument(html, { lowerCaseAttributeNames: false, lowerCaseTags: false });
  const walk = (n) => {
    if (n.type === "tag" && n.name === "main") return n;
    for (const c of n.children || []) {
      const hit = walk(c);
      if (hit) return hit;
    }
    return null;
  };
  return walk(doc);
}

function bodyClass(html) {
  const m = html.match(/<body([^>]*)>/);
  const c = m?.[1].match(/class="([^"]*)"/);
  return c?.[1] ?? "";
}

mkdirSync(OUT, { recursive: true });

const pages = [
  ["index.html", "HomeMain"],
  ["product.html", "ProductMain"],
  ["benchmarks.html", "BenchmarksMain"],
  ["bit.html", "BitMain"],
  ["runners.html", "RunnersMain"],
  ["integrations.html", "IntegrationsMain"],
  ["pricing.html", "PricingMain"],
  ["about.html", "AboutMain"],
  ["changelog.html", "ChangelogMain"],
  ["privacy.html", "PrivacyMain"],
  ["terms.html", "TermsMain"],
  ["404.html", "NotFoundMain"],
];

for (const [file, name] of pages) {
  const html = readFileSync(join(SRC, file), "utf8");
  const main = extractMain(html);
  if (!main) throw new Error("no main in " + file);
  const inner = (main.children || []).map((c) => render(c, "    ")).filter(Boolean).join("\n");
  const cls = bodyClass(html);
  const src = `/* Generated from the approved mockup ${file}. Shared chrome lives in PublicChrome. */
export const bodyClass = ${JSON.stringify(cls)};

export function ${name}() {
  return (
    <main id="main">
${inner}
    </main>
  );
}
`;
  writeFileSync(join(OUT, `${name}.tsx`), src);
  console.log(name, src.length);
}
