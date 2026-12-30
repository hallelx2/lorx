// The Worker cannot read content/docs. Fail if the bundled Markdown is missing, stale, or if
// the docs renderer still reads the filesystem.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { spawnSync } from "node:child_process";

const site = new URL("..", import.meta.url).pathname;
const renderer = readFileSync(join(site, "src/module/docs/content.server.ts"), "utf8");
if (renderer.includes("node:fs") || renderer.includes("readFileSync")) {
  console.error("content.server.ts still reads the filesystem");
  process.exit(1);
}

const before = readFileSync(join(site, "src/module/docs/markdown.generated.ts"), "utf8");
const run = spawnSync(process.execPath, [join(site, "scripts/bundle-docs.mjs")], { encoding: "utf8" });
if (run.status !== 0) {
  console.error(run.stderr || run.stdout);
  process.exit(1);
}
const after = readFileSync(join(site, "src/module/docs/markdown.generated.ts"), "utf8");
if (before !== after) {
  console.error("markdown.generated.ts is stale; run node scripts/bundle-docs.mjs");
  process.exit(1);
}
if (!after.includes("get-started/install")) {
  console.error("bundled docs are missing get-started/install");
  process.exit(1);
}
console.log("docs bundle check passed");
