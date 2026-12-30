const SRC: Record<string, string> = {
  Lorx: "/marks/lorx.svg",
  act: "/marks/act.png",
  "Forgejo Actions": "/marks/forgejo.svg",
  Forgejo: "/marks/forgejo.svg",
  "GitLab Runner": "/marks/gitlab.svg",
  GitLab: "/marks/gitlab.svg",
  ripgrep: "/marks/ripgrep.png",
  express: "/marks/express.svg",
  flask: "/marks/flask.svg",
  cobra: "/marks/cobra.png",
};

export function benchMarkSrc(name: string): string | undefined {
  return SRC[name];
}

export function BenchMark({ name }: { name: string }) {
  const src = SRC[name];
  if (!src) return null;
  return <img className="bm-logo" src={src} alt="" width={16} height={16} />;
}
