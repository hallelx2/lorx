#!/usr/bin/env node
// Writes content/docs/bit/reference.md from bit's own help (HAL-1715), so the reference says
// exactly what the binary does. Run it after bit's commands change:
//   node scripts/bit-reference.mjs ../../target/debug/bit
// Commands that don't work yet are left out (NOT_YET), so no one is sent to one.
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";

const BIT = process.argv[2];
if (!BIT) {
  console.error("usage: node scripts/bit-reference.mjs <path to bit>");
  process.exit(2);
}
/** Commands listed in bit's help that don't work yet, left out of the page (none today). */
const NOT_YET = new Set([]);

const help = (path) => execFileSync(BIT, [...path, "--help"], { encoding: "utf8" });
const version = execFileSync(BIT, ["--version"], { encoding: "utf8" }).trim();

/** The subcommands a help text lists, without `help` and what isn't ready. */
function subcommands(text) {
  const m = text.match(/\nCommands:\n([\s\S]*?)\n\n/);
  if (!m) return [];
  return m[1]
    .split("\n")
    .map((l) => l.trim().split(/\s+/)[0])
    .filter((c) => c && c !== "help" && !NOT_YET.has(c));
}

/** Help text as Markdown: the description, then Usage/Arguments/Options as a code block. */
function section(path, text) {
  const [about, ...rest] = text.split("\nUsage:");
  const body = "Usage:" + rest.join("\nUsage:");
  // The command list is the next headings' job, not this block's.
  const usage = body.replace(/\nCommands:\n[\s\S]*?\n\n/, "\n").trimEnd();
  const depth = Math.min(path.length + 1, 4);
  return [`${"#".repeat(depth)} bit ${path.join(" ")}`, "", about.trim(), "", "```text", usage, "```", ""].join("\n");
}

const out = [];
function walk(path) {
  const text = help(path);
  if (path.length) out.push(section(path, text));
  for (const sub of subcommands(text)) walk([...path, sub]);
}
walk([]);

const page = `---
title: bit command reference
description: Every bit command and option, from bit's own help (${version}).
---

This page is generated from \`bit --help\` (${version}). Every command also prints its own help with \`--help\`.

Commands that talk to Lorx find the host the same way: the \`--host\` given, else \`LORX_HOST\`, else the host you signed in to, else \`git.lorx.space\`. Commands about a repository use this checkout's Lorx remote unless you pass \`--repo owner/name\`.

${out.join("\n")}`;
const file = join(new URL("..", import.meta.url).pathname, "content/docs/bit/reference.md");
writeFileSync(file, page);
console.log(`wrote ${file}: ${out.length} commands (${version})`);
