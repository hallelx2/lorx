// Brings design-source/site/ up to date with the OpenDesign project without losing the fixes made
// here (HAL-1639). design-source/.upstream.json records each project file's hash as of the last
// sync: the base of a three-way comparison, file by file.
//
//   the project changed, this copy did not   -> take the project's
//   this copy changed, the project did not   -> keep this copy (a fix made here)
//   both changed, differently                -> a conflict: nothing is written, the files are named
//
//   node scripts/sync-design-site.mjs <project>/site             # sync
//   node scripts/sync-design-site.mjs <project>/site --baseline  # record the project as the base
//   SYNC_OVERWRITE=1 ...                                          # conflicts take the project's
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";

const ROOT = new URL("..", import.meta.url).pathname;
const SRC = process.argv[2];
const DST = join(ROOT, "design-source/site");
const MANIFEST = join(ROOT, "design-source/.upstream.json");
if (!SRC || !existsSync(SRC)) throw new Error(`no OpenDesign site at ${SRC}`);

const skip = (p) => p.endsWith(".artifact.json");
function files(dir) {
  const out = [];
  const walk = (d) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = join(d, e.name);
      if (e.isDirectory()) walk(p);
      else if (!skip(p)) out.push(relative(dir, p));
    }
  };
  if (existsSync(dir)) walk(dir);
  return out;
}
const hash = (p) => (existsSync(p) ? createHash("sha256").update(readFileSync(p)).digest("hex") : null);
const upstream = Object.fromEntries(files(SRC).map((f) => [f, hash(join(SRC, f))]));
const write = (m) => writeFileSync(MANIFEST, JSON.stringify(Object.fromEntries(Object.entries(m).sort()), null, 1) + "\n");

if (process.argv.includes("--baseline")) {
  write(upstream);
  console.log(`recorded ${Object.keys(upstream).length} project files as the sync base`);
  process.exit(0);
}
if (!existsSync(MANIFEST)) throw new Error("no design-source/.upstream.json: run with --baseline once, when design-source is known to hold the project plus only local fixes");
const base = JSON.parse(readFileSync(MANIFEST, "utf8"));

const take = [], kept = [], conflicts = [];
for (const f of new Set([...Object.keys(upstream), ...files(DST), ...Object.keys(base)])) {
  const up = upstream[f] ?? null, here = hash(join(DST, f)), was = base[f] ?? null;
  if (up === here) continue;
  if (here === was) take.push(f);
  else if (up === was) kept.push(f);
  else conflicts.push(f);
}
const overwrite = process.env.SYNC_OVERWRITE === "1";
if (conflicts.length && !overwrite) {
  console.error("Changed both in the OpenDesign project and here since the last sync; nothing was written:");
  for (const f of conflicts) console.error(`  ${f}`);
  console.error("Merge each by hand (both versions are on disk), then sync again; SYNC_OVERWRITE=1 takes the project's.");
  process.exit(1);
}
for (const f of [...take, ...(overwrite ? conflicts : [])]) {
  const to = join(DST, f);
  if (upstream[f] === undefined) rmSync(to, { force: true });
  else {
    mkdirSync(dirname(to), { recursive: true });
    copyFileSync(join(SRC, f), to);
  }
}
write(upstream);
console.log(`design-source/site: ${take.length} taken from the project, ${kept.length} local fixes kept${overwrite && conflicts.length ? `, ${conflicts.length} conflicts overwritten` : ""}`);
for (const f of kept) console.log(`  kept ${f}`);
