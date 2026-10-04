export function blocks(lines: string[]) {
  const out = [];
  for (let i = 0; i < lines.length; i++) {
    let j = i;
    for (; j < lines.length; j++) {
      if (lines[j].startsWith(">>>>>>>")) break;
    }
    out.push(lines.slice(i, j));
    i = j;
  }
  return out;
}
