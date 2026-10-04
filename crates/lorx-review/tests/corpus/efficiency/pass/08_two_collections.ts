export function cross(left: number[], right: number[]) {
  let n = 0;
  for (const a of left) {
    for (const b of right) {
      if (a === b) n++;
    }
  }
  return n;
}
