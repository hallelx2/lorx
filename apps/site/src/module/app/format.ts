// Times as the design shows them ("12m", "3h", "Sep 21"), computed where the page is rendered.

/** Short relative time: "just now", "12m", "3h", "2d", then "Sep 21" (or "Sep 21, 2025"). */
export function ago(iso: string, now: number = Date.now()): string {
  const t = new Date(iso).getTime();
  const s = Math.max(0, Math.round((now - t) / 1000));
  if (s < 45) return "just now";
  const m = Math.round(s / 60);
  if (m < 60) return `${m}m`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h}h`;
  const d = Math.round(h / 24);
  if (d < 7) return `${d}d`;
  const date = new Date(t);
  const sameYear = date.getUTCFullYear() === new Date(now).getUTCFullYear();
  return date.toLocaleDateString("en-GB", { month: "short", day: "numeric", ...(sameYear ? {} : { year: "numeric" }), timeZone: "UTC" }).replace(/^(\d+) (\w+)/, "$2 $1");
}

/** The full timestamp, for a title attribute. */
export function exact(iso: string): string {
  return new Date(iso).toUTCString();
}

/** "1 repository", "3 repositories". */
export function plural(n: number, one: string, many: string): string {
  return `${n.toLocaleString("en")} ${n === 1 ? one : many}`;
}

/** "just now", "12m ago", "on Sep 21": `ago` as a phrase that follows a verb. */
export function agoPhrase(iso: string, now: number = Date.now()): string {
  const a = ago(iso, now);
  if (a === "just now") return a;
  return /^\d+[mhd]$/.test(a) ? `${a} ago` : `on ${a}`;
}
