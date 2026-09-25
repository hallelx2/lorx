import "server-only";
import { branchesPath } from "@/lib/paths";
import { getRefs } from "./data.server";
import { ago } from "./format";
import type { RefMenu } from "./components/bits";

/**
 * The ref switcher's lists: every branch (default first) and tag, each linking to `hrefFor(name)`,
 * so switching keeps the visitor on the same kind of page (tree, file, history).
 */
export async function refMenu(owner: string, repo: string, current: string, hrefFor: (ref: string) => string): Promise<RefMenu> {
  const [branches, tags] = await Promise.all([getRefs(owner, repo, "branch"), getRefs(owner, repo, "tag")]);
  const sorted = [...branches].sort((a, b) => Number(b.default) - Number(a.default) || (b.committed_at ?? "").localeCompare(a.committed_at ?? ""));
  return {
    current,
    branches: sorted.map((b) => ({ name: b.name, href: hrefFor(b.name), note: b.default ? "default" : b.committed_at ? ago(b.committed_at) : undefined })),
    tags: [...tags]
      .sort((a, b) => (b.committed_at ?? "").localeCompare(a.committed_at ?? ""))
      .map((t) => ({ name: t.name, href: hrefFor(t.name), note: t.committed_at ? ago(t.committed_at) : undefined })),
    allBranchesHref: branchesPath(owner, repo),
  };
}

/** A ref for display: names as they are, a full sha shortened. */
export function refLabel(ref: string): string {
  return /^[0-9a-f]{40,64}$/i.test(ref) ? ref.slice(0, 7) : ref;
}
