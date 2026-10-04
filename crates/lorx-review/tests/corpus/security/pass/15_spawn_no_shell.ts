export function run(dir: string, args: string[]) {
  spawn(`${dir}/bin/tool`, args);
}
