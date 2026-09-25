// Small formatting helpers shared by the server views and the client leaves.
import { crPath, crsPath } from "@/lib/paths";

/** "just now", "5 minutes ago", "3 days ago", or a date for anything older than a month. */
export function ago(iso: string | null | undefined, now: number = Date.now()): string {
  if (!iso) return "";
  const t = new Date(iso).getTime();
  const s = Math.max(0, Math.round((now - t) / 1000));
  if (s < 45) return "just now";
  const m = Math.round(s / 60);
  if (m < 60) return `${m} minute${m === 1 ? "" : "s"} ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} hour${h === 1 ? "" : "s"} ago`;
  const d = Math.round(h / 24);
  if (d < 31) return `${d} day${d === 1 ? "" : "s"} ago`;
  return `on ${new Date(t).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" })}`;
}

/** A short "5m", "3h", "2d" for timeline rows. */
export function short(iso: string, now: number = Date.now()): string {
  const s = Math.max(0, Math.round((now - new Date(iso).getTime()) / 1000));
  if (s < 60) return "now";
  const m = Math.round(s / 60);
  if (m < 60) return `${m}m`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h}h`;
  const d = Math.round(h / 24);
  if (d < 31) return `${d}d`;
  return new Date(iso).toLocaleDateString("en-GB", { day: "numeric", month: "short" });
}

/** The full timestamp, for title attributes. */
export function exact(iso: string): string {
  return new Date(iso).toUTCString();
}

export const plural = (n: number | bigint, one: string, many = `${one}s`) => `${n} ${Number(n) === 1 ? one : many}`;

export const sha7 = (sha: string | null | undefined) => (sha ?? "").slice(0, 7);

/** New change request form, with the branches picked in advance when given. */
export function crNewPath(owner: string, repo: string, base?: string, head?: string): string {
  const q = new URLSearchParams();
  if (base) q.set("base", base);
  if (head) q.set("head", head);
  const s = q.toString();
  return `${crsPath(owner, repo)}/new${s ? `?${s}` : ""}`;
}

/** The conflict editor for a change request. */
export function crConflictsPath(owner: string, repo: string, n: number | string): string {
  return `${crPath(owner, repo, n)}/conflicts`;
}

export const METHOD_LABEL = { merge: "Create a merge commit", squash: "Squash and merge", rebase: "Rebase and merge" } as const;
export const METHOD_DONE = { merge: "merged with a merge commit", squash: "squashed and merged", rebase: "rebased and merged" } as const;
