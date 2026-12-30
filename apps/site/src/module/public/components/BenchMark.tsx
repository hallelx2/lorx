const SRC: Record<string, string> = {
  Lorx: "/marks/lorx.svg",
  "Forgejo Actions": "/marks/forgejo.svg",
  Forgejo: "/marks/forgejo.svg",
  "GitLab Runner": "/marks/gitlab.svg",
  GitLab: "/marks/gitlab.svg",
  ripgrep: "/marks/ripgrep.svg",
  express: "/marks/express.svg",
  flask: "/marks/flask.svg",
  cobra: "/marks/cobra.png",
};

export function benchMarkSrc(name: string): string | undefined {
  if (name === "act") return undefined;
  return SRC[name];
}

export function benchMarkHtml(name: string): string {
  if (name === "act") {
    return `<svg class="bm-logo bm-act" viewBox="0 0 24 24" width="20" height="20" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="2.5" y="4" width="19" height="16" rx="2"/><path d="m7 9.5 3 2.5-3 2.5"/><path d="M12.5 15H17"/></svg>`;
  }
  const src = SRC[name];
  return src ? `<img class="bm-logo" src="${src}" alt="" width="20" height="20">` : "";
}

export function BenchMark({ name }: { name: string }) {
  if (name === "act") {
    return (
      <svg className="bm-logo bm-act" viewBox="0 0 24 24" width={20} height={20} aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
        <rect x="2.5" y="4" width="19" height="16" rx="2" />
        <path d="m7 9.5 3 2.5-3 2.5" />
        <path d="M12.5 15H17" />
      </svg>
    );
  }
  const src = SRC[name];
  if (!src) return null;
  return <img className="bm-logo" src={src} alt="" width={20} height={20} />;
}
