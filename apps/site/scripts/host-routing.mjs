// Host routing on the local Workers runtime. fetch() cannot set Host, so this uses node:http.
// Start the preview with --infer-origin-from-routes=false, or Wrangler rewrites every Host to lorx.space.
// Production routes on Host only. Local preview may ignore Host, so a local Host may also send X-Forwarded-Host.
import { readdirSync } from "node:fs";
import http from "node:http";
import { join } from "node:path";

const base = new URL(process.env.BASE ?? "http://localhost:8787");
const failures = [];
const check = (ok, msg) => {
  if (!ok) failures.push(msg);
};

function docPages() {
  const root = new URL("../content/docs", import.meta.url).pathname;
  const pages = [];
  for (const section of readdirSync(root, { withFileTypes: true })) {
    if (!section.isDirectory()) continue;
    for (const file of readdirSync(join(root, section.name))) {
      if (file.endsWith(".md")) pages.push(`${section.name}/${file.slice(0, -3)}`);
    }
  }
  return pages.sort();
}

function hit(path, host, extra = {}) {
  return new Promise((resolve, reject) => {
    const req = http.request(
      {
        hostname: base.hostname,
        port: base.port,
        path,
        method: "GET",
        headers: { host, ...extra },
      },
      (res) => {
        const chunks = [];
        res.on("data", (c) => chunks.push(c));
        res.on("end", () => {
          const body = Buffer.concat(chunks);
          resolve({
            status: res.statusCode,
            location: res.headers.location ?? null,
            type: res.headers["content-type"] ?? "",
            body,
            text: body.toString("utf8"),
          });
        });
      },
    );
    req.on("error", reject);
    req.end();
  });
}

const bitRoot = await hit("/", "bit.lorx.space");
check(bitRoot.status === 301 || bitRoot.status === 308, `bit root status ${bitRoot.status}`);
check((bitRoot.location ?? "").includes("lorx.space/bit"), `bit root location ${bitRoot.location}`);

for (const file of ["/install.sh", "/install.ps1"]) {
  const bit = await hit(file, "bit.lorx.space");
  const site = await hit(file, "lorx.space");
  check(bit.status === 200, `bit ${file} status ${bit.status}`);
  check(site.status === 200, `site ${file} status ${site.status}`);
  check(bit.body.length > 20, `bit ${file} body`);
  check(bit.type.includes("text/"), `bit ${file} type ${bit.type}`);
}

const docsHome = await hit("/", "docs.lorx.space");
check(docsHome.status === 200, `docs home status ${docsHome.status}`);
check(docsHome.text.includes("Build, test and review"), "docs home body");
check(!docsHome.text.includes("site-foot"), "docs home still has the marketing footer");
check(docsHome.text.includes("/favicon.svg"), "docs home missing adaptive favicon");
check(docsHome.text.includes("https://lorx.space/sign-up"), "docs header does not link back to lorx.space");
check(docsHome.text.includes("https://lorx.space/product"), "docs header product link does not go to lorx.space");

// Host ignored, forwarded host kept: links and routing must still agree.
// A runtime that ignores Host still routes and renders links from X-Forwarded-Host.
const forwardedDocs = await hit("/", "localhost", { host: "localhost", "x-forwarded-host": "docs.lorx.space" });
check(forwardedDocs.status === 200, `forwarded docs host status ${forwardedDocs.status}`);
check(forwardedDocs.text.includes("https://lorx.space/sign-up"), "forwarded docs host header does not link back to lorx.space");

const pages = docPages();
check(pages.includes("api/overview"), "docs pages are missing api/overview");
check(pages.length >= 19, `expected every docs page, found ${pages.length}`);

for (const page of pages) {
  const html = await hit(`/${page}`, "docs.lorx.space");
  check(html.status === 200, `docs ${page} status ${html.status}`);
  check(html.text.includes("https://lorx.space/sign-up"), `docs ${page} header does not link back to lorx.space`);
  check(html.text.includes('href="/') || html.text.includes("https://docs.lorx.space/"), `docs ${page} links are not on the docs host`);

  const md = await hit(`/${page}.md`, "docs.lorx.space");
  check(md.status === 200, `docs ${page}.md status ${md.status}`);
  check(md.type.includes("markdown"), `docs ${page}.md type ${md.type}`);
  check(md.text.startsWith("# "), `docs ${page}.md body`);

  const old = await hit(`/docs/${page}`, "lorx.space");
  check(old.status === 301 || old.status === 308, `old docs ${page} status ${old.status}`);
  check((old.location ?? "").includes(`docs.lorx.space/${page}`), `old docs ${page} location ${old.location}`);

  const oldMd = await hit(`/docs/${page}.md`, "lorx.space");
  check(oldMd.status === 301 || oldMd.status === 308, `old docs ${page}.md status ${oldMd.status}`);
  check((oldMd.location ?? "").includes(`docs.lorx.space/${page}.md`), `old docs ${page}.md location ${oldMd.location}`);
}

const docsPage = await hit("/get-started/install", "docs.lorx.space");
check(docsPage.text.includes("bit.lorx.space/install.sh"), "docs install page missing the new install host");
check(docsPage.text.includes('href="/get-started/') || docsPage.text.includes('href="/ci/'), "docs page links are not rooted on docs.lorx.space");
check(docsPage.text.includes("https://docs.lorx.space/og.png"), "docs page is missing the docs-host OG image");
check(docsPage.text.includes("summary_large_image"), "docs page is missing summary_large_image");

const apiDoc = await hit("/api/overview", "docs.lorx.space");
check(apiDoc.status === 200, `docs api overview status ${apiDoc.status}`);
check(apiDoc.text.includes("git.lorx.space/api/v1"), "docs api overview body");

const apiProxy = await hit("/api/v1/openapi.json", "lorx.space");
check(apiProxy.status === 200, `api proxy status ${apiProxy.status}`);
check(apiProxy.type.includes("json"), `api proxy type ${apiProxy.type}`);
check(apiProxy.text.includes("openapi") || apiProxy.text.includes("OpenAPI") || apiProxy.text.includes("\"paths\""), "api proxy body");

const localDocs = await hit("/docs/get-started/install", "localhost");
check(localDocs.status === 200, `local docs status ${localDocs.status}`);
const localIpDocs = await hit("/docs/api/overview", "127.0.0.1");
check(localIpDocs.status === 200, `local ip docs api overview status ${localIpDocs.status}`);

const css = await hit("/css/design/v8-docs.css", "docs.lorx.space");
const font = await hit("/fonts/host-grotesk-var.ttf", "docs.lorx.space");
check(css.status === 200, `docs css status ${css.status}`);
check(font.status === 200, `docs font status ${font.status}`);

const llms = await hit("/llms.txt", "docs.lorx.space");
check(llms.status === 200, `docs llms status ${llms.status}`);
check(llms.text.includes("https://docs.lorx.space/"), "llms.txt does not link to docs.lorx.space");
check(llms.text.includes("https://docs.lorx.space/api/overview.md"), "llms.txt is missing the API docs page");

const spoofed = await hit("/", "lorx.space", { "x-forwarded-host": "docs.lorx.space" });
check(spoofed.status === 200, `spoofed forwarded host status ${spoofed.status}`);
check(!spoofed.text.includes("Build, test and review"), "lorx.space served docs because of X-Forwarded-Host");
check(spoofed.text.includes("https://lorx.space/og.png") || spoofed.text.includes("CI that only runs"), "spoofed forwarded host did not stay on the marketing site");

const homeHtml = await hit("/", "lorx.space");
check(homeHtml.text.includes("https://lorx.space/og.png"), "home is missing the absolute OG image");
check(homeHtml.text.includes("summary_large_image"), "home is missing summary_large_image");
check(homeHtml.text.includes('content="1200"'), "home OG image is missing width");
check(homeHtml.text.includes("Lorx: Fast CI you can trust."), "home OG image is missing alt text");

for (const host of ["lorx.space", "docs.lorx.space"]) {
  const og = await hit("/og.png", host);
  check(og.status === 200, `${host} og.png status ${og.status}`);
  check(og.type.includes("image/png"), `${host} og.png type ${og.type}`);
  check(og.body.length > 1000, `${host} og.png body`);
}

if (failures.length) {
  console.error(failures.join("\n"));
  process.exit(1);
}
console.log(`host routing checks passed (${pages.length} docs pages)`);
