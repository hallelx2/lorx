// Syntax highlighting for the code view, from the rules in design-source/mobile/code.html,
// producing [token, text] segments instead of HTML. Tokens: k keyword, s string, c comment,
// n number, t text-ish (indented markdown), "" plain.
export type Tok = "k" | "s" | "c" | "n" | "t" | "";
export type Seg = [Tok, string];

const RUST_KW = "use|pub|fn|struct|impl|let|mut|if|else|return|loop|async|await|self|Self|crate|for|in|match|Ok|Err";

function scan(line: string, re: RegExp, pick: (m: RegExpMatchArray) => Tok): Seg[] {
  const out: Seg[] = [];
  let at = 0;
  for (const m of line.matchAll(re)) {
    if (m.index! > at) out.push(["", line.slice(at, m.index)]);
    out.push([pick(m), m[0]]);
    at = m.index! + m[0].length;
  }
  if (at < line.length) out.push(["", line.slice(at)]);
  return out;
}

function rust(line: string): Seg[] {
  if (/^\s*\/\/\//.test(line)) return [["c", line]];
  const re = new RegExp(`(\\/\\/.*$)|("(?:[^"\\\\]|\\\\.)*")|\\b(${RUST_KW})\\b|\\b(\\d+)\\b`, "g");
  return scan(line, re, (m) => (m[1] ? "c" : m[2] ? "s" : m[3] ? "k" : "n"));
}

function config(line: string): Seg[] {
  if (/^\s*#/.test(line)) return [["c", line]];
  if (/^\[.*\]$/.test(line)) return [["k", line]];
  const key = line.match(/^(\s*-?\s*)([\w.-]+)(\s*[:=])/);
  const head: Seg[] = key ? [["", key[1]], ["k", key[2]], ["", key[3]]] : [];
  const rest = key ? line.slice(key[0].length) : line;
  return [...head, ...scan(rest, /"(?:[^"\\]|\\.)*"/g, () => "s")];
}

function markdown(line: string): Seg[] {
  if (/^#/.test(line)) return [["k", line]];
  if (/^ {4}/.test(line)) return [["t", line]];
  return [["", line]];
}

export function highlight(line: string, ext: string): Seg[] {
  if (ext === "md") return markdown(line);
  if (ext === "yml" || ext === "toml" || ext === "nix") return config(line);
  return rust(line);
}

export const LANG: Record<string, string> = { rs: "Rust", yml: "YAML", toml: "TOML", md: "Markdown", nix: "Nix" };
