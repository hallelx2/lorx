// Converts the design handoff in design-source/site/*.html into Next.js views.
//
// The handoff is the source of truth for markup and page CSS. Re-run after the
// design changes: `bun run convert`. Generated files carry a header saying so;
// edit the design, not the output. Interactions live in hand-written modules
// under src/module/site/behaviors/ and are not generated.
import { readFileSync, writeFileSync, mkdirSync, readdirSync, existsSync } from "node:fs";
import { join, basename } from "node:path";
import { parseDocument } from "htmlparser2";

const ROOT = new URL("..", import.meta.url).pathname;
const SRC = join(ROOT, "design-source/site");

// Two feature modules share one route table, so a link in either can reach any page.
const MODULES = {
  site: {
    dir: "src/module/site",
    behaviors: "PageBehaviors",
    routeGroup: (key) => (key === "register" ? "(marketing)/(auth)" : "(marketing)/(site)"),
    pages: {
      index: { name: "Home", route: "/" },
      product: { name: "Product", route: "/product" },
      pricing: { name: "Pricing", route: "/pricing" },
      docs: { name: "Docs", route: "/docs" },
      about: { name: "About", route: "/about" },
      company: { name: "Company", route: "/company" },
      register: { name: "Register", route: "/register" },
    },
  },
  app: {
    dir: "src/module/app",
    behaviors: "AppPageBehaviors",
    routeGroup: () => "(app)",
    pages: {
      dashboard: { name: "Dashboard", route: "/dashboard" },
      repo: { name: "Repo", route: "/repo" },
      "repo-new": { name: "RepoNew", route: "/repo-new" },
      "change-requests": { name: "ChangeRequests", route: "/change-requests" },
      "change-request": { name: "ChangeRequest", route: "/change-request" },
      issues: { name: "Issues", route: "/issues" },
      issue: { name: "Issue", route: "/issue" },
      projects: { name: "Projects", route: "/projects" },
      actions: { name: "Actions", route: "/actions" },
      run: { name: "Run", route: "/run" },
      workflows: { name: "Workflows", route: "/workflows" },
      inbox: { name: "Inbox", route: "/inbox" },
      agents: { name: "Agents", route: "/agents" },
      profile: { name: "Profile", route: "/profile" },
      org: { name: "Org", route: "/org" },
      "settings-general": { name: "SettingsGeneral", route: "/settings/general" },
      "settings-access": { name: "SettingsAccess", route: "/settings/access" },
      "settings-rules": { name: "SettingsRules", route: "/settings/rules" },
      "settings-secrets": { name: "SettingsSecrets", route: "/settings/secrets" },
      "settings-webhooks": { name: "SettingsWebhooks", route: "/settings/webhooks" },
      "settings-runners": { name: "SettingsRunners", route: "/settings/runners" },
      "settings-account": { name: "SettingsAccount", route: "/settings/account" },
      "settings-org": { name: "SettingsOrg", route: "/settings/org" },
      search: { name: "Search", route: "/search" },
      compare: { name: "Compare", route: "/compare" },
      releases: { name: "Releases", route: "/releases" },
      device: { name: "Device", route: "/device" },
      error: { name: "Error", route: "/error" },
    },
  },
};
const PAGES = Object.fromEntries(Object.values(MODULES).flatMap((m) => Object.entries(m.pages)));
const moduleOf = (key) => Object.entries(MODULES).find(([, m]) => key in m.pages)?.[0];

// Inline handlers in the handoff, rewritten as data-onclick-* attributes that
// behaviors/site.ts handles (a prefix the design itself never uses). Unknown handlers fail the conversion.
const HANDLERS = [
  [/^lorxToast\('([^']*)'\)$/, (m) => ({ "data-onclick-toast": m[1] })],
  [
    /^const on=this\.getAttribute\('aria-checked'\)!=='true';this\.setAttribute\('aria-checked',on\);lorxToast\(on\?'([^']*)':'([^']*)'\)$/,
    (m) => ({ "data-onclick": "toggle-checked", "data-onclick-toast-on": m[1], "data-onclick-toast-off": m[2] }),
  ],
  [
    /^this\.closest\('\.approve'\)\.dataset\.state='approved';lorxToast\('([^']*)'\)$/,
    (m) => ({ "data-onclick": "approve", "data-onclick-toast": m[1] }),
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

/** Rewrites `page.html` references and asset paths inside page scripts to the port's routes. */
function rewriteScript(code) {
  return code
    .replace(/\.\.\/assets\//g, "/assets/")
    .replace(/(?<=["'`])([a-z][a-z-]*)\.html\b/g, (m, key) => {
      if (!PAGES[key]) throw new Error(`script links to unknown page ${m}`);
      return PAGES[key].route;
    });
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
  // data-od-id is kept: the design's CSS targets some of them (e.g. [data-od-id="centre"]).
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
  // The design edits these in place; React only needs to be told that's intended.
  if ("contenteditable" in a) out.push("suppressContentEditableWarning");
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

let CTX = {};
const SLOTS = {
  appbar: () => "", // rendered by the (app) layout
  repo: (pad) => {
    const props = [`rtab=${str(CTX.rtab ?? "")}`];
    if (CTX.repo) props.push(`repo=${str(CTX.repo)}`);
    if (CTX.empty) props.push("empty");
    if (CTX.private) props.push("isPrivate");
    CTX.uses.add("RepoHeader");
    return `${pad}<RepoHeader ${props.join(" ")} />\n`;
  },
  "settings-nav": (pad) => {
    CTX.uses.add("SettingsNav");
    return `${pad}<SettingsNav active=${str(CTX.set ?? "")} />\n`;
  },
};

function jsx(node, indent, parent) {
  const pad = "  ".repeat(indent);
  if (node.type === "tag" && node.attribs["data-slot"]) {
    const slot = SLOTS[node.attribs["data-slot"]];
    if (!slot) throw new Error(`unknown slot ${node.attribs["data-slot"]}`);
    return slot(pad);
  }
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

const escapeTemplate = (s) => s.replace(/\\/g, "\\\\").replace(/`/g, "\\`").replace(/\$\{/g, "\\${");
const banner = (file) => `// GENERATED by scripts/convert.mjs from design-source/site/${file}. Do not edit by hand.\n`;
const parse = (html) => parseDocument(html, { lowerCaseAttributeNames: false, lowerCaseTags: false, recognizeSelfClosing: true });

const inits = { site: [], app: [] };
// The design's <body data-*> attributes (other than data-page), mirrored onto <body> while the page is mounted.
const bodyData = (attrs) => {
  const data = Object.fromEntries(Object.entries(attrs).filter(([k]) => k.startsWith("data-") && k !== "data-page").map(([k, v]) => [k.slice(5).replace(/-(.)/g, (_, c) => c.toUpperCase()), v]));
  return Object.keys(data).length ? ` body={${JSON.stringify(data)}}` : "";
};
for (const file of readdirSync(SRC).filter((f) => f.endsWith(".html")).sort()) {
  const key = basename(file, ".html");
  const mod = moduleOf(key);
  if (!mod) throw new Error(`no route for ${file}: add it to MODULES`);
  const { dir, behaviors } = MODULES[mod];
  const page = PAGES[key];
  const doc = parse(readFileSync(join(SRC, file), "utf8"));
  const html = findAll(doc, (n) => n.name === "html")[0];
  const head = findAll(html, (n) => n.name === "head")[0];
  const body = findAll(html, (n) => n.name === "body")[0];

  const title = text(findAll(head, (n) => n.name === "title")[0]);
  const description = findAll(head, (n) => n.name === "meta" && n.attribs.name === "description")[0]?.attribs.content ?? "";
  const css = findAll(head, (n) => n.name === "style").map(text).join("\n");
  const b = body.attribs;
  CTX = { rtab: b["data-rtab"], set: b["data-set"], repo: b["data-repo"], empty: b["data-empty"], private: b["data-private"], uses: new Set() };

  const content = (body.children ?? []).filter((n) => n.type === "tag" && n.name !== "script" && !(mod === "site" && n.attribs["data-slot"]));
  const markup = content.map((n) => jsx(n, 3)).join("");
  const name = key === "index" ? "home" : key;

  mkdirSync(join(ROOT, dir, "styles"), { recursive: true });
  mkdirSync(join(ROOT, dir, "views"), { recursive: true });
  mkdirSync(join(ROOT, dir, "behaviors/pages"), { recursive: true });
  writeFileSync(join(ROOT, dir, "styles", `${key}.ts`), `${banner(file)}const css = String.raw\`${escapeTemplate(css)}\`;\nexport default css;\n`);

  const imports = [
    markup.includes("<Link") && 'import Link from "next/link";',
    `import css from "../styles/${key}";`,
    `import { ${behaviors} } from "../behaviors/${behaviors}";`,
    ...[...CTX.uses].map((c) => `import { ${c} } from "../components/${c}";`),
  ].filter(Boolean);
  const metaName = page.name[0].toLowerCase() + page.name.slice(1) + "Meta";
  writeFileSync(
    join(ROOT, dir, "views", `${page.name}View.tsx`),
    `${banner(file)}${imports.join("\n")}

export const ${metaName} = { title: ${str(title)}, description: ${str(description)} };

export function ${page.name}View() {
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css }} />
${markup}      <${behaviors} page=${str(name)}${bodyData(b)} />
    </>
  );
}
`,
  );

  // The route file is a thin loader: metadata and the view.
  const routeDir = join(ROOT, "src/app", MODULES[mod].routeGroup(key), page.route);
  mkdirSync(routeDir, { recursive: true });
  // App pages are the authority on access: each confirms the session with the API before it
  // renders (src/proxy.ts only checks a cookie is present; layouts do not re-run on every
  // navigation).
  const gate = mod === "app";
  // A screen wired to the API has a hand-written page.tsx (its loader); it has no GENERATED
  // banner, and is left alone.
  const pageFile = join(routeDir, "page.tsx");
  const handWritten = existsSync(pageFile) && !readFileSync(pageFile, "utf8").startsWith("// GENERATED");
  if (!handWritten) writeFileSync(
    pageFile,
    `// GENERATED by scripts/convert.mjs. Do not edit by hand.
import type { Metadata } from "next";
${gate ? 'import { requireSession } from "@/lib/session.server";\n' : ""}import { ${page.name}View, ${metaName} } from "@/module/${mod}/views/${page.name}View";

export const metadata: Metadata = ${metaName};

${gate ? `export default async function Page() {\n  await requireSession(${str(page.route)});\n  return <${page.name}View />;\n}` : `export default function Page() {\n  return <${page.name}View />;\n}`}
`,
  );

  // Page scripts: each inline <script> becomes an init function. Listeners are
  // tracked and removed on navigation by the behaviors component, so no cleanup code is needed here.
  const scripts = findAll(doc, (n) => n.name === "script" && !n.attribs.src)
    .map(text)
    .filter((code) => !code.includes('localStorage.getItem("lorx-theme")'))
    .map(rewriteScript);
  if (scripts.length) {
    // Embedded verbatim: re-indenting would change multi-line template strings inside the script.
    const bodyJs = scripts.map((code) => `{\n${code}\n}`).join("\n");
    writeFileSync(
      join(ROOT, dir, "behaviors/pages", `${name}.js`),
      // Timer functions arrive as parameters so they shadow the globals: the page's timers are tracked and cleared when it unmounts.
      `${banner(file)}/* global LorxTerm, LorxApp, lorxToast, lorxValidate */\nexport default function init({ setTimeout, setInterval, clearTimeout, clearInterval, requestAnimationFrame, cancelAnimationFrame }) {\n${bodyJs}\n}\n`,
    );
    inits[mod].push(name);
  }
  console.log(`${mod.padEnd(4)} ${file.padEnd(24)} -> ${page.route.padEnd(20)} ${content.length} nodes, ${css.length} B css, ${scripts.length} script(s)`);
}
for (const [mod, list] of Object.entries(inits)) {
  const id = (n) => n.replace(/-(.)/g, (_, c) => c.toUpperCase());
  writeFileSync(
    join(ROOT, MODULES[mod].dir, "behaviors/pages/index.ts"),
    `// GENERATED by scripts/convert.mjs. Do not edit by hand.\n${list.map((n) => `import ${id(n)} from "./${n}.js";`).join("\n")}\n\nimport type { PageTimers } from "@/lib/wire-page";\n\nexport const pageInits: Record<string, (timers: PageTimers) => void> = { ${list.map((n) => `${str(n)}: ${id(n)}`).join(", ")} };\n`,
  );
}

// Route table for the app shell: design file -> route, and route -> active app-bar tab.
const navOf = Object.fromEntries(
  Object.keys(MODULES.app.pages).map((key) => [PAGES[key].route, readFileSync(join(SRC, key + ".html"), "utf8").match(/<body[^>]*data-nav="([^"]*)"/)?.[1] ?? ""]),
);
writeFileSync(
  join(ROOT, "src/module/app/routes.ts"),
  `// GENERATED by scripts/convert.mjs. Do not edit by hand.
/** Design file name (without .html) to route, for every page in the site and the app. */
export const ROUTES: Record<string, string> = ${JSON.stringify(Object.fromEntries(Object.entries(PAGES).map(([k, p]) => [k, p.route])), null, 2)};

/** Route to the app-bar tab it highlights (body[data-nav] in the design). */
export const NAV_BY_ROUTE: Record<string, string> = ${JSON.stringify(navOf, null, 2)};

/** Resolves a design link such as "issues.html?view=board" to its route. */
export function route(href: string): string {
  const m = href.match(/^([a-z][a-z-]*)\.html(.*)$/);
  if (!m) return href;
  const r = ROUTES[m[1]];
  if (!r) throw new Error(\`unknown page \${href}\`);
  return r + m[2];
}
`,
);

// Icon sprites and brand mark, lifted from the shared scripts so they stay in sync with the design.
const COMPONENTS = join(ROOT, "src/module/site/components");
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

// The app's sprite is built in js/app.js with a small helper; evaluate that template with the same helper.
const appJs = readFileSync(join(SRC, "js/app.js"), "utf8");
const S = (id, d, extra = "") => `<symbol id="${id}" viewBox="0 0 24 24"><path d="${d}" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"${extra}/></symbol>`;
if (!appJs.includes('const S = (id, d, extra = \'\') => `<symbol id="${id}" viewBox="0 0 24 24"><path d="${d}" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"${extra}/></symbol>`;'))
  throw new Error("js/app.js sprite helper changed; update S in scripts/convert.mjs");
const appSpriteTpl = appJs.match(/body\.insertAdjacentHTML\('afterbegin', `(<svg[\s\S]*?<\/svg>)`\);/)[1];
const appSprite = new Function("S", "return `" + appSpriteTpl + "`;")(S);
mkdirSync(join(ROOT, "src/module/app/components"), { recursive: true });
writeFileSync(
  join(ROOT, "src/module/app/components/AppSprite.tsx"),
  `// GENERATED by scripts/convert.mjs from design-source/site/js/app.js. Do not edit by hand.\nconst sprite = String.raw\`${escapeTemplate(appSprite)}\`;\n\nexport function AppSprite() {\n  return <div style={{ display: "contents" }} dangerouslySetInnerHTML={{ __html: sprite }} />;\n}\n`,
);
console.log(`site sprite ${sprite.length} B, app sprite ${appSprite.length} B`);
