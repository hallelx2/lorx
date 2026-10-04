export function run(cmd: string) {
  spawn(`git ${cmd}`, { shell: true });
}
