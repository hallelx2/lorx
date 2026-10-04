export function clone(url: string) {
  execFile("git", ["clone", url]);
}
