"use client";

import Link from "next/link";
import { useMemo, useState } from "react";
import { Icon } from "@/module/app/components/Icon";

export type RefItem = { name: string; href: string; note?: string };

type Props = {
  /** What the button shows: the branch or tag name, or a short sha. */
  current: string;
  branches: RefItem[];
  tags: RefItem[];
  /** Where "View all branches" goes. */
  allBranchesHref: string;
};

/**
 * The design's branch and tag switcher (repo.html's #m-branch), with the repository's real refs.
 * Opening and closing is app.js's data-dd menu; this leaf only filters and switches tabs. Each
 * ref links to the same page at that ref.
 */
export function RefPicker({ current, branches, tags, allBranchesHref }: Props) {
  const [kind, setKind] = useState<"b" | "t">(tags.some((t) => t.name === current) ? "t" : "b");
  const [q, setQ] = useState("");
  const list = useMemo(() => {
    const all = kind === "b" ? branches : tags;
    const needle = q.trim().toLowerCase();
    return needle ? all.filter((r) => r.name.toLowerCase().includes(needle)) : all;
  }, [kind, q, branches, tags]);
  const close = () => window.LorxApp?.closeMenus();
  return (
    <div className="dd">
      <button className="fbtn branch-btn" data-dd="m-branch" aria-expanded="false" aria-haspopup="listbox" title={current}>
        <Icon id={kind === "t" && tags.some((t) => t.name === current) ? "d-tag" : "i-branch"} />
        <span data-branch="" style={{ maxWidth: "220px", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
          {current}
        </span>
        <Icon id="d-chev-d" />
      </button>
      <div className="menu left bmenu" id="m-branch" hidden>
        <div className="seg2" role="tablist">
          <button role="tab" aria-selected={kind === "b"} onClick={() => setKind("b")}>
            Branches
          </button>
          <button role="tab" aria-selected={kind === "t"} onClick={() => setKind("t")}>
            Tags
          </button>
        </div>
        <input
          className="inp"
          placeholder={kind === "b" ? "Find a branch" : "Find a tag"}
          aria-label="Find a branch or tag"
          value={q}
          onChange={(e) => setQ(e.target.value)}
        />
        <div role="listbox" style={{ maxHeight: "320px", overflowY: "auto" }}>
          {list.length ? (
            list.map((r) => (
              <Link key={r.name} className="opt" role="option" aria-selected={r.name === current} href={r.href} onClick={close}>
                {r.name === current ? <Icon id="d-ok" className="ok" /> : <span style={{ width: "14px", flex: "none" }} />}
                <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{r.name}</span>
                {r.note ? <small>{r.note}</small> : null}
              </Link>
            ))
          ) : (
            <p className="muted" style={{ padding: "8px 10px", fontSize: "13.5px" }}>
              {(kind === "b" ? branches : tags).length ? "Nothing matches." : kind === "b" ? "No branches." : "No tags yet."}
            </p>
          )}
        </div>
        {kind === "b" ? (
          <Link href={allBranchesHref} className="opt" onClick={close} style={{ borderTop: "1px solid var(--line)", marginTop: "6px", borderRadius: 0 }}>
            <span style={{ width: "14px", flex: "none" }} />
            View all branches
          </Link>
        ) : null}
      </div>
    </div>
  );
}
