// The file's place in the repository: every directory above it opened, beside the code. It is
// streamed in after the file, and a listing that fails is left out rather than failing the page.
import Link from "next/link";
import { Ico } from "@/module/app/components/Ico";
import { blobPath, treePath } from "@/lib/paths";
import { getTree, type TreeEntry } from "../data.server";
import { Refs, type RefMenu } from "./bits";

type Props = { owner: string; repo: string; gitRef: string; sha: string; path: string };

const order = (a: TreeEntry, b: TreeEntry) => Number(b.kind === "dir") - Number(a.kind === "dir") || a.name.localeCompare(b.name);

export function FileTreeFrame({ menu, children }: { menu: RefMenu; children: React.ReactNode }) {
  return (
    <aside className="ftree" aria-label="Files">
      <div className="ft-h">
        <Refs menu={menu} />
      </div>
      {children}
    </aside>
  );
}

export async function FileTree({ owner, repo, gitRef, sha, path }: Props) {
  const parts = path.split("/");
  const dirs = parts.map((_, i) => parts.slice(0, i).join("/")); // "", "a", "a/b"
  const listings = await Promise.all(dirs.map((d) => getTree(owner, repo, sha, d, true).catch(() => null)));
  const rows: { e: TreeEntry; depth: number; open: boolean }[] = [];
  const walk = (depth: number) => {
    const t = listings[depth];
    if (!t || t === "empty") return;
    for (const e of [...t.entries].sort(order)) {
      const open = e.kind === "dir" && dirs[depth + 1] === e.path;
      rows.push({ e, depth, open });
      if (open) walk(depth + 1);
    }
  };
  walk(0);
  if (!rows.length) return null;
  return (
    <ul>
      {rows.map(({ e, depth, open }) => {
        const on = e.path === path;
        const name = (
          <>
            <Ico n={e.kind === "dir" ? "folder" : e.kind === "submodule" ? "link" : "file"} />
            <span>{e.name}</span>
          </>
        );
        const cls = [`d${Math.min(depth, 6)}`, open ? "open" : "", on ? "on" : ""].filter(Boolean).join(" ");
        return (
          <li key={e.path} className={cls}>
            {e.kind === "submodule" ? (
              name
            ) : (
              <Link prefetch={false} aria-current={on ? "page" : undefined} href={e.kind === "dir" ? treePath(owner, repo, gitRef, e.path) : blobPath(owner, repo, gitRef, e.path)}>
                {name}
              </Link>
            )}
          </li>
        );
      })}
    </ul>
  );
}
