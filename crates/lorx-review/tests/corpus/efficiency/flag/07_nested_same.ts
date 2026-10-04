export function dupes(runs: Run[]) {
  let n = 0;
  for (const a of runs) {
    for (const b of runs) {
      if (a.id === b.id) n++;
    }
  }
  return n;
}
