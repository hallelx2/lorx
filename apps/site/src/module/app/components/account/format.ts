import { useEffect, useState } from "react";

// Times and labels on the account settings screen, in the design's words ("used 2 hours ago",
// "expires in 21 days"). The server sends RFC 3339 timestamps; the wording is ours.

const UNITS: [limit: number, seconds: number, one: string][] = [
  [60, 1, "second"],
  [3600, 60, "minute"],
  [86_400, 3600, "hour"],
  [86_400 * 30, 86_400, "day"],
  [86_400 * 365, 86_400 * 30, "month"],
  [Infinity, 86_400 * 365, "year"],
];

/** "3 days" for a span of seconds. */
function span(s: number): string {
  for (const [limit, unit, one] of UNITS) {
    if (s < limit) {
      const n = Math.max(1, Math.round(s / unit));
      return `${n} ${one}${n === 1 ? "" : "s"}`;
    }
  }
  return "";
}

/** "2 hours ago", "in 21 days", or "just now". */
export function relative(iso: string, now: number = Date.now()): string {
  const s = Math.round((new Date(iso).getTime() - now) / 1000);
  if (Math.abs(s) < 45) return "just now";
  return s > 0 ? `in ${span(s)}` : `${span(-s)} ago`;
}

// Spelled out rather than left to Intl: Node and browsers disagree ("Sept" and "Sep"), and the
// server's HTML must match the browser's first render.
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const pad = (n: number) => String(n).padStart(2, "0");

/** "25 Sep 2026". */
export function day(iso: string): string {
  const d = new Date(iso);
  return `${d.getUTCDate()} ${MONTHS[d.getUTCMonth()]} ${d.getUTCFullYear()}`;
}

/** "25 Sep 2026, 16:47 UTC": the exact moment, for titles. */
export function exact(iso: string): string {
  const d = new Date(iso);
  return `${day(iso)}, ${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())} UTC`;
}

export const USAGE_LABEL: Record<"auth" | "signing" | "both", string> = {
  both: "Push and signing",
  auth: "Push only",
  signing: "Signing only",
};

/** The token permission areas, in the design's order and words. */
export const AREAS = [
  ["code", "Code"],
  ["change_requests", "Change requests"],
  ["issues", "Issues"],
  ["runs", "Runs and artifacts"],
  ["releases", "Releases"],
] as const;

export type Area = (typeof AREAS)[number][0];
export type Level = "none" | "read" | "write";

/**
 * "Now" for relative times in client components: the server's render time first, so the
 * server's HTML and the first client render agree (no hydration mismatch), then the browser's
 * clock, ticking each minute.
 */
export function useNow(serverNow: number): number {
  const [now, setNow] = useState(serverNow);
  useEffect(() => {
    setNow(Date.now());
    const id = setInterval(() => setNow(Date.now()), 60_000);
    return () => clearInterval(id);
  }, []);
  return now;
}
