// Host routing on the local Workers runtime. fetch() cannot set Host, so this uses node:http.
// Start the preview with --infer-origin-from-routes=false, or Wrangler rewrites every Host to lorx.space.
import http from "node:http";

const base = new URL(process.env.BASE ?? "http://127.0.0.1:8787");
const failures = [];
const check = (ok, msg) => {
  if (!ok) failures.push(msg);
};

function hit(path, host) {
  return new Promise((resolve, reject) => {
    const req = http.request(
      { hostname: base.hostname, port: base.port, path, method: "GET", headers: { host } },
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

const docsPage = await hit("/get-started/install", "docs.lorx.space");
check(docsPage.status === 200, `docs page status ${docsPage.status}`);
check(docsPage.text.includes("bit.lorx.space/install.sh"), "docs install page missing the new install host");
check(docsPage.text.includes('href="/get-started/') || docsPage.text.includes('href="/ci/'), "docs page links are not rooted on docs.lorx.space");
check(docsPage.text.includes("https://docs.lorx.space/og.png"), "docs page is missing the docs-host OG image");
check(docsPage.text.includes("summary_large_image"), "docs page is missing summary_large_image");

const docsMd = await hit("/get-started/install.md", "docs.lorx.space");
check(docsMd.status === 200, `docs md status ${docsMd.status}`);
check(docsMd.type.includes("markdown"), `docs md type ${docsMd.type}`);

const oldDocs = await hit("/docs/get-started/install", "lorx.space");
check(oldDocs.status === 301 || oldDocs.status === 308, `old docs status ${oldDocs.status}`);
check((oldDocs.location ?? "").includes("docs.lorx.space/get-started/install"), `old docs location ${oldDocs.location}`);

const oldMd = await hit("/docs/get-started/install.md", "lorx.space");
check(oldMd.status === 301 || oldMd.status === 308, `old md status ${oldMd.status}`);
check((oldMd.location ?? "").includes("docs.lorx.space/get-started/install.md"), `old md location ${oldMd.location}`);

const localDocs = await hit("/docs/get-started/install", "localhost");
check(localDocs.status === 200, `local docs status ${localDocs.status}`);

const css = await hit("/css/design/v8-docs.css", "docs.lorx.space");
const font = await hit("/fonts/host-grotesk-var.ttf", "docs.lorx.space");
check(css.status === 200, `docs css status ${css.status}`);
check(font.status === 200, `docs font status ${font.status}`);

const llms = await hit("/llms.txt", "docs.lorx.space");
check(llms.status === 200, `docs llms status ${llms.status}`);
check(llms.text.includes("https://docs.lorx.space/"), "llms.txt does not link to docs.lorx.space");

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
console.log("host routing checks passed");
