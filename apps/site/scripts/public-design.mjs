// Regression checks for the public redesign against the approved design.
import { chromium } from "playwright";

const base = process.env.BASE ?? "http://127.0.0.1:4042";
const browser = await chromium.launch({ chromiumSandbox: true });
const failures = [];
const check = (ok, msg) => {
  if (!ok) failures.push(msg);
};

const page = await browser.newPage({ viewport: { width: 1440, height: 1100 } });
await page.goto(`${base}/`, { waitUntil: "networkidle" });
await page.evaluate(() => document.fonts.ready);
const sheets = await page.evaluate(() => [...document.querySelectorAll('link[rel="stylesheet"]')].map((l) => l.getAttribute("href") || ""));
check(sheets.some((h) => h.includes("/css/design/site.css")), "home does not load the mockup site.css");
check(sheets.some((h) => h.includes("/css/design/v8-hero.css")), "home does not load v8-hero.css");
check(!sheets.some((h) => h.includes("public.css") || h.includes("lorx.css")), "home loads a non-mockup stylesheet");
const font = await page.evaluate(() => getComputedStyle(document.querySelector("h1")).fontFamily);
check(font.includes("Host Grotesk"), `hero font is ${font}`);
const loaded = await page.evaluate(() => [...document.fonts].some((f) => f.family === "Host Grotesk" && f.status === "loaded"));
check(loaded, "Host Grotesk did not load");
const tilt = await page.evaluate(() => getComputedStyle(document.querySelector(".tilt")).transform);
check(tilt !== "none", "dashboard tilt is missing");

await page.goto(`${base}/docs/get-started/install`, { waitUntil: "networkidle" });
const docs = await page.evaluate(() => ({
  hash: [...document.querySelectorAll(".dx-article h2")].some((h) => h.textContent.trim().startsWith("#")),
  steps: document.querySelectorAll(".dstep").length,
  codeTop: document.querySelectorAll(".dx-article .code .code-top .copy").length,
  fig: !!document.querySelector(".dx-fig"),
  chips: document.querySelectorAll(".dx-chips li").length,
  label: getComputedStyle(document.querySelector(".docs-label")).textDecorationLine,
  tocPad: getComputedStyle(document.querySelector(".dt-toc a")).paddingLeft,
}));
check(!docs.hash, "docs heading still shows a # anchor");
check(docs.steps >= 4, `install steps ${docs.steps}`);
check(docs.codeTop >= 1, "copy button is not inside the code header");
check(docs.fig, "install page is missing its figure");
check(docs.chips >= 3, "install page is missing chips");
check(docs.label === "none", `Docs label decoration ${docs.label}`);
check(parseFloat(docs.tocPad) >= 12, `TOC padding ${docs.tocPad}`);

await page.goto(`${base}/docs`, { waitUntil: "networkidle" });
const homeArts = await page.locator(".dh-art svg").count();
check(homeArts >= 6, `docs home illustrations ${homeArts}`);

await page.goto(`${base}/docs/bit/reference`, { waitUntil: "networkidle" });
const tiles = await page.locator(".ci-tile").count();
check(tiles >= 12, `command grid ${tiles}`);

await page.goto(`${base}/changelog`, { waitUntil: "networkidle" });
const changelog = await page.locator("main").innerText();
check(!/No bit-v|Cargo\.toml|Current tree/.test(changelog), "changelog still shows developer notes");
check(changelog.includes("bit 0.1.6"), "changelog is missing bit 0.1.6");

await page.goto(`${base}/benchmarks`, { waitUntil: "networkidle" });
const bench = await page.locator("main").innerText();
check(!bench.includes("Block depth shows the time"), "benchmarks still claim block depth shows the time");

const mobile = await browser.newPage({ viewport: { width: 390, height: 844 } });
await mobile.goto(`${base}/`, { waitUntil: "networkidle" });
const overflow = await mobile.evaluate(() => {
  const frame = document.querySelector(".hero-frame").getBoundingClientRect();
  const bits = [...document.querySelectorAll(".hero5 .pl8, .hero5 .cmd, .hero5 .cmd .copy")].map((el) => el.getBoundingClientRect());
  return bits.filter((r) => r.right > frame.right + 1 || r.left < frame.left - 1).length;
});
check(overflow === 0, `mobile hero overflow count ${overflow}`);

await browser.close();
if (failures.length) {
  console.error(failures.join("\n"));
  process.exit(1);
}
console.log("public design checks passed");
