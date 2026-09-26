// A year of contributions as a calendar (HAL-1597): a column per week, Sunday at the top, each
// day shaded by how busy it was compared with the account's other busy days. Rendered on the
// server from GET /users/{username}/contributions; no script.
import type { Contributions } from "../server/activity";

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

export const calendarCss = String.raw`
  .cal { display: grid; gap: 10px; padding: 18px 20px 16px; }
  .cal-h { font-size: 14px; color: var(--fg); }
  .cal-h b { font-weight: 650; }
  .cal-scroll { overflow-x: auto; direction: rtl; scrollbar-width: thin; }
  /* One grid for labels and days: the weeks share the card's width (at least 10px a day, so a
     phone scrolls, opening on the latest weeks), and every day is square. */
  .cal-in { direction: ltr; display: grid; column-gap: 3px; row-gap: 3px; align-items: center; min-width: 0; }
  .cal-in .mo { font-size: 11px; color: var(--muted); white-space: nowrap; line-height: 14px; }
  .cal-in .dl { font-size: 10.5px; color: var(--muted); line-height: 1; }
  .cd { aspect-ratio: 1; width: 100%; border-radius: 2.5px; background: var(--tint-2); box-shadow: inset 0 0 0 1px color-mix(in oklab, var(--line) 60%, transparent); }
  .cd.out { visibility: hidden; }
  .cd.l1 { background: color-mix(in oklch, var(--accent) 30%, var(--tint-2)); }
  .cd.l2 { background: color-mix(in oklch, var(--accent) 55%, var(--tint-2)); }
  .cd.l3 { background: color-mix(in oklch, var(--accent) 80%, var(--tint-2)); }
  .cd.l4 { background: var(--accent); }
  .cal-f { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; font-size: 12px; color: var(--muted); }
  .cal-key { display: inline-flex; align-items: center; gap: 3px; }
  .cal-key .cd { display: inline-block; width: 11px; }
  .cal-key span:first-child { margin-right: 4px; }
  .cal-key span:last-child { margin-left: 4px; }
`;

type Cell = { date: string; count: number; inRange: boolean };

function iso(d: Date): string {
  return d.toISOString().slice(0, 10);
}

function parse(date: string): Date {
  return new Date(`${date}T00:00:00Z`);
}

function addDays(d: Date, n: number): Date {
  return new Date(d.getTime() + n * 86_400_000);
}

/** Thresholds between the four shades: the quartiles of the busy days' counts. */
function thresholds(counts: number[]): [number, number, number] {
  const busy = counts.filter((c) => c > 0).sort((a, b) => a - b);
  if (!busy.length) return [1, 1, 1];
  const q = (p: number) => busy[Math.min(busy.length - 1, Math.floor(p * busy.length))];
  return [q(0.25), q(0.5), q(0.75)];
}

function level(count: number, [a, b, c]: [number, number, number]): number {
  if (count <= 0) return 0;
  if (count <= a) return 1;
  if (count <= b) return 2;
  if (count <= c) return 3;
  return 4;
}

function describe(count: number, date: string): string {
  const d = parse(date);
  const when = `${WEEKDAYS[d.getUTCDay()]}, ${d.getUTCDate()} ${MONTHS[d.getUTCMonth()]} ${d.getUTCFullYear()}`;
  return `${count === 0 ? "No" : count} contribution${count === 1 ? "" : "s"} on ${when}`;
}

export function ContributionCalendar({ data, subject }: { data: Contributions; subject: "you" | string }) {
  const byDate = new Map(data.days.map((d) => [d.date, d.count]));
  const from = parse(data.from);
  const to = parse(data.to);
  // Whole weeks, Sunday first, from the week holding `from` to the week holding `to`.
  const start = addDays(from, -from.getUTCDay());
  const end = addDays(to, 6 - to.getUTCDay());
  const cells: Cell[] = [];
  for (let d = start; d <= end; d = addDays(d, 1)) {
    const date = iso(d);
    cells.push({ date, count: byDate.get(date) ?? 0, inRange: d >= from && d <= to });
  }
  const weeks = Math.ceil(cells.length / 7);
  const cut = thresholds(cells.map((c) => c.count));
  // A month's label sits over the first week whose Sunday is in it, if there is room for it.
  const months: { week: number; label: string }[] = [];
  let last = -1;
  for (let w = 0; w < weeks; w++) {
    const m = parse(cells[w * 7].date).getUTCMonth();
    if (m !== last) {
      // Room for three weeks after it (a label spans three), and apart from the one before.
      if (w + 3 <= weeks && (!months.length || w - months[months.length - 1].week >= 3)) months.push({ week: w, label: MONTHS[m] });
      last = m;
    }
  }
  const total = data.total;
  const who = subject === "you" ? "You made" : `${subject} made`;
  const summary = `${who} ${total.toLocaleString("en-US")} contribution${total === 1 ? "" : "s"} between ${data.from} and ${data.to}`;
  return (
    <div className="cal" data-calendar="" data-total={total}>
      <div className="cal-h">
        <b>{total.toLocaleString("en-US")}</b>
        {` contribution${total === 1 ? "" : "s"} in the last year`}
      </div>
      <div className="cal-scroll">
        <div
          className="cal-in"
          role="img"
          aria-label={summary}
          style={{ gridTemplateColumns: `28px repeat(${weeks}, minmax(10px, 1fr))`, minWidth: `${28 + weeks * 13}px` }}
        >
          {months.map((m) => (
            <span key={`m${m.week}`} className="mo" aria-hidden="true" style={{ gridRow: 1, gridColumn: `${m.week + 2} / span ${Math.min(3, weeks - m.week)}` }}>
              {m.label}
            </span>
          ))}
          {[
            [1, "Mon"],
            [3, "Wed"],
            [5, "Fri"],
          ].map(([d, label]) => (
            <span key={label} className="dl" aria-hidden="true" style={{ gridRow: Number(d) + 2, gridColumn: 1 }}>
              {label}
            </span>
          ))}
          {cells.map((c, i) => (
            <span
              key={c.date}
              aria-hidden="true"
              className={`cd ${c.inRange ? `l${level(c.count, cut)}` : "out"}`}
              style={{ gridRow: (i % 7) + 2, gridColumn: Math.floor(i / 7) + 2 }}
              title={c.inRange ? describe(c.count, c.date) : undefined}
              data-date={c.date}
              data-count={c.count}
            />
          ))}
        </div>
      </div>
      <div className="cal-f">
        <span>
          {`${data.commits.toLocaleString("en-US")} commit${data.commits === 1 ? "" : "s"}, ${data.change_requests} change request${data.change_requests === 1 ? "" : "s"}, ${data.reviews} review${data.reviews === 1 ? "" : "s"}`}
        </span>
        <span className="cal-key" aria-hidden="true">
          <span>Less</span>
          {[0, 1, 2, 3, 4].map((l) => (
            <span key={l} className={`cd l${l}`} />
          ))}
          <span>More</span>
        </span>
      </div>
    </div>
  );
}
