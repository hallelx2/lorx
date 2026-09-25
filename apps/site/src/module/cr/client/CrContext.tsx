"use client";
// What the interactive parts of one change request page share: which request it is, what the
// viewer may do, and the inline comments waiting to go out with a review.
import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import type { AnchorIn } from "../types";

export type PendingComment = { key: string; body: string; anchor: AnchorIn };

export type CrInfo = {
  owner: string;
  repo: string;
  n: number;
  title: string;
  body: string;
  state: string;
  author: string | null;
  /** The signed-in viewer; null for a visitor reading a public repository. */
  me: string | null;
  canEdit: boolean;
  /** Admin of the repository: may delete anyone's comment. */
  isAdmin: boolean;
  headSha: string;
  headRef: string;
  baseRef: string;
  latestRevision: number;
};

type Ctx = CrInfo & {
  pending: PendingComment[];
  addPending: (c: Omit<PendingComment, "key">) => void;
  removePending: (key: string) => void;
  clearPending: () => void;
};

const C = createContext<Ctx | null>(null);

export function CrProvider({ info, children }: { info: CrInfo; children: React.ReactNode }) {
  const storeKey = `lorx-review:${info.owner}/${info.repo}#${info.n}`;
  const [pending, setPending] = useState<PendingComment[]>([]);
  // Drafted inline comments survive a reload (per browser), as a half-written review should.
  useEffect(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(storeKey) ?? "[]") as PendingComment[];
      if (Array.isArray(saved) && saved.length) setPending(saved);
    } catch {}
  }, [storeKey]);
  const persist = useCallback(
    (next: PendingComment[]) => {
      try {
        if (next.length) localStorage.setItem(storeKey, JSON.stringify(next));
        else localStorage.removeItem(storeKey);
      } catch {}
      return next;
    },
    [storeKey],
  );
  const addPending = useCallback((c: Omit<PendingComment, "key">) => setPending((p) => persist([...p, { ...c, key: `${Date.now()}-${Math.random().toString(36).slice(2, 8)}` }])), [persist]);
  const removePending = useCallback((key: string) => setPending((p) => persist(p.filter((x) => x.key !== key))), [persist]);
  const clearPending = useCallback(() => setPending(persist([])), [persist]);
  const value = useMemo(() => ({ ...info, pending, addPending, removePending, clearPending }), [info, pending, addPending, removePending, clearPending]);
  return <C.Provider value={value}>{children}</C.Provider>;
}

export function useCr(): Ctx {
  const v = useContext(C);
  if (!v) throw new Error("useCr() outside CrProvider");
  return v;
}

/** The path parameters every change request call takes. */
export function crParams(c: CrInfo) {
  return { path: { owner: c.owner, repo: c.repo, number: c.n } };
}
