#!/usr/bin/env node
// Checks the docs against what Lorx actually does (HAL-1715):
// - every `bit …` command in content/docs and the agent skill exists in the given bit, and every
//   option it uses is one that command takes;
// - every /docs/… link points at a page that exists;
// - every API call named (`GET /repos/{owner}/{repo}/runs`, full URLs too) is in the committed
//   OpenAPI document.
//   node scripts/check-docs.mjs ../../target/debug/bit
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const BIT = process.argv[2];
if (!BIT) {
  console.error("usage: node scripts/check-docs.mjs <path to bit>");
  process.exit(2);
}
const SITE = new URL("..", import.meta.url).pathname;
const CONTENT = join(SITE, "content/docs");
const files = [];
(function walk(d) {
  for (const f of readdirSync(d)) {
    const p = join(d, f);
    if (statSync(p).isDirectory()) walk(p);
    else if (f.endsWith(".md")) files.push(p);
  }
})(CONTENT);
files.push(join(SITE, "public/skills/lorx/SKILL.md"));

let failures = 0;
const fail = (file, msg) => {
  failures++;
  console.log(`FAIL ${file.replace(SITE, "")}: ${msg}`);
};

// bit's command tree: each command path's help, and the options it takes.
const helpCache = new Map();
function help(path) {
  const key = path.join(" ");
  if (!helpCache.has(key)) {
    try {
      helpCache.set(key, execFileSync(BIT, [...path, "--help"], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }));
    } catch {
      helpCache.set(key, null);
    }
  }
  return helpCache.get(key);
}
const subcommands = (text) => {
  const m = text?.match(/\nCommands:\n([\s\S]*?)\n\n/);
  return m ? m[1].split("\n").map((l) => l.trim().split(/\s+/)[0]).filter(Boolean) : [];
};
// Also accept aliases: "[alias: ls]".
const aliases = (text) => [...(text?.matchAll(/^\s+(\S+)\s.*\[alias: ([^\]]+)\]/gm) ?? [])].map((m) => [m[2], m[1]]);

function checkCommand(file, line) {
  const words = line.trim().split(/\s+/);
  if (words[0] !== "bit") return;
  const path = [];
  let i = 1;
  for (; i < words.length; i++) {
    const w = words[i];
    const parent = help(path);
    const alias = aliases(parent).find(([a]) => a === w)?.[1];
    if (subcommands(parent).includes(w)) path.push(w);
    else if (alias) path.push(alias);
    else break;
  }
  const text = help(path);
  if (text === null) return fail(file, `\`bit ${path.join(" ")}\` has no help`);
  if (path.length === 0 && words.length > 1 && !words[1].startsWith("-")) return fail(file, `\`${line.trim()}\`: no command "${words[1]}"`);
  if (/\nCommands:\n/.test(text) && i === words.length && path.length && !/<COMMAND>\]?$/m.test("")) {
    // A group named alone (e.g. `bit cr`) is fine: it prints its help.
  }
  for (const w of words.slice(i)) {
    const flag = w.match(/^(--?[a-zA-Z][\w-]*)/)?.[1];
    if (!flag || flag === "--") continue;
    if (!new RegExp(`(^|[\\s,])${flag.replace(/[-]/g, "\\-")}([\\s,=]|$)`, "m").test(text)) {
      fail(file, `\`${line.trim()}\`: \`bit ${path.join(" ")}\` takes no ${flag}`);
    }
  }
}

// The docs' pages.
const pages = new Set(
  files
    .filter((f) => f.startsWith(CONTENT))
    .map((f) => "/docs/" + f.slice(CONTENT.length + 1).replace(/\.md$/, "")),
);

// Every page file is in the navigation (src/module/docs/nav.ts), and every entry has a file.
const nav = readFileSync(join(SITE, "src/module/docs/nav.ts"), "utf8");
const listed = new Set(
  [...nav.matchAll(/id: "([^"]+)",[^\n]*pages: \[([^\]]*)\]/g)].flatMap((m) =>
    [...m[2].matchAll(/"([^"]+)"/g)].map((p) => `/docs/${m[1]}/${p[1]}`),
  ),
);
for (const p of pages) if (!listed.has(p)) fail(join(CONTENT, p.slice(6) + ".md"), "not in the docs navigation (src/module/docs/nav.ts)");
for (const p of listed) if (!pages.has(p)) fail(join(SITE, "src/module/docs/nav.ts"), `lists ${p}, which has no file`);

// The API's paths, as templates made into patterns.
const spec = JSON.parse(readFileSync(join(SITE, "../../crates/lorx-server/openapi.json"), "utf8"));
const routes = Object.entries(spec.paths).flatMap(([p, ops]) =>
  Object.keys(ops).map((m) => [m.toUpperCase(), new RegExp("^" + p.replace(/\{[^}]+\}/g, "[^/?]+") + "(\\?.*)?$")]),
);
function checkApi(file, method, path) {
  const full = path.startsWith("/api/v1") ? path : `/api/v1${path}`;
  const concrete = full.replace(/<[^>]+>/g, "x").replace(/\$\([^)]*\)/g, "x").replace(/\{[^}]+\}/g, "x").replace(/…/g, "x");
  if (!routes.some(([m, re]) => m === method && re.test(concrete))) fail(file, `${method} ${full} is not in the API`);
}

for (const file of files) {
  const text = readFileSync(file, "utf8");
  // Commands: lines in shell code blocks, and inline `bit …` spans outside code blocks. Fences
  // are followed line by line, whatever their language, so one never swallows the next.
  const SHELL = new Set(["", "sh", "bash", "console", "powershell"]);
  let fence = null; // the open block's language, or null outside one
  const prose = [];
  for (const line of text.split("\n")) {
    const f = line.match(/^\s*```(\S*)/);
    if (f) {
      fence = fence === null ? f[1] : null;
      continue;
    }
    if (fence === null) {
      prose.push(line);
      continue;
    }
    if (!SHELL.has(fence)) continue;
    const cmd = line.replace(/#.*$/, "").trim();
    for (const part of cmd.split(/&&|\||;/)) if (part.trim().startsWith("bit ")) checkCommand(file, part.trim().replace(/\s[<(].*$/, ""));
  }
  if (fence !== null) fail(file, "a code block is never closed");
  for (const span of prose.join("\n").matchAll(/`(bit [^`]+)`/g)) {
    for (const part of span[1].split(/,\s*|&&|\|/)) if (part.trim().startsWith("bit ")) checkCommand(file, part.trim().replace(/\s[<(].*$/, ""));
  }
  // Links into the docs.
  for (const link of text.matchAll(/\]\((\/docs\/[^)#\s]+)/g)) {
    const target = link[1].replace(/\.md$/, "");
    if (!pages.has(target)) fail(file, `link to ${link[1]}: no such page`);
  }
  // API calls: "GET /…" and full URLs.
  for (const call of text.matchAll(/\b(GET|POST|PATCH|PUT|DELETE) (\/[^\s`|]+)/g)) checkApi(file, call[1], call[2]);
  for (const url of text.matchAll(/https:\/\/git\.lorx\.space(\/api\/v1\/[^\s`"')]+)/g)) {
    if (url[1] !== "/api/v1/openapi.json") checkApi(file, "GET", url[1]);
  }
}

console.log(failures ? `\n${failures} problem(s)` : `docs match bit (${execFileSync(BIT, ["--version"], { encoding: "utf8" }).trim()}) and the API`);
process.exit(failures ? 1 : 0);
