export function clone(url: string) {
  exec(`git clone ${url}`);
}
