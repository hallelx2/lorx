// Small formatters shared by the repository pages. Server and client safe.

/** "just now", "5 minutes ago", "3 days ago", then a date for anything older than a year. */
export function ago(iso: string, now: number = Date.now()): string {
  const s = Math.max(0, Math.round((now - new Date(iso).getTime()) / 1000));
  const unit = (n: number, u: string) => `${n} ${u}${n === 1 ? "" : "s"} ago`;
  if (s < 45) return "just now";
  if (s < 3600) return unit(Math.max(1, Math.round(s / 60)), "minute");
  if (s < 86400) return unit(Math.round(s / 3600), "hour");
  if (s < 86400 * 30) return unit(Math.round(s / 86400), "day");
  if (s < 86400 * 365) return unit(Math.round(s / (86400 * 30)), "month");
  return `on ${day(iso)}`;
}

/** "Sep 25, 2026" */
export function day(iso: string): string {
  return new Date(iso).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric", timeZone: "UTC" });
}

/** "Today", "Yesterday", then the date (days in UTC, like every date here). */
export function dayLabel(iso: string, now: number = Date.now()): string {
  const d = day(iso);
  if (d === day(new Date(now).toISOString())) return "Today";
  if (d === day(new Date(now - 86_400_000).toISOString())) return "Yesterday";
  return d;
}

/** "Sep 25, 2026, 14:57 UTC" */
export function stamp(iso: string): string {
  const d = new Date(iso);
  return `${day(iso)}, ${d.toISOString().slice(11, 16)} UTC`;
}

/** 812 B, 4.1 KB, 2.3 MB */
export function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

export function plural(n: number, one: string, many = `${one}s`): string {
  return `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;
}

const IMAGE = /\.(png|jpe?g|gif|webp|avif|bmp|ico)$/i;
/** A file the browser can show as an image. */
export const isImage = (path: string) => IMAGE.test(path);
