"use client";
// One job's log, as the design's log screen: the run's jobs beside the lines, grouped into steps, the failing or
// running step open, search that opens the steps it matches, expand all, and download.
//
// Lines come from GET /runs/{n}/jobs/{job}/log in order, `after` the last sequence number held,
// read a page at a time to catch up. While the job runs, its log stream (…/log/stream, Server-Sent
// Events, HAL-2182) then brings each new line as the runner sends it; EventSource reconnects by
// itself with the last line's seq, so nothing is lost or repeated. The newest line stays in view
// unless the reader has scrolled up. Without EventSource it reads again every 30 s. The runner marks a step's start with
// `▶ <step>` and, at the end, each step's outcome with `■ <step>: <outcome>`; those markers
// structure the panel. The outcome line stays in the step so a failure that printed nothing
// still shows its exit.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, unwrap } from "@/lib/api";
import { messageOf } from "@/module/cr/client/mutate";
import { Ico } from "@/module/app/components/Ico";
import { St, type Kind } from "@/module/app/components/State";
import { lookOf, stepTime, type Job, type LogLine, type Look } from "../format";

type Props = {
  owner: string;
  repo: string;
  run: number;
  /** The run's attempt: a re-run starts each job's log afresh (from seq 1), under the same job id. */
  runAttempt: number;
  job: Job;
  /** The page's heading and the list of the run's jobs, rendered on the server. */
  head: React.ReactNode;
  nav: React.ReactNode;
};

const KIND: Record<Look, Kind> = { ok: "passed", bad: "failed", run: "running", skip: "out" };

type Group = { name: string; lines: { n: number; text: string }[]; look: Look; time: string; setup: boolean };

const START = "▶ ";
const END = "■ ";
const CACHED_SUFFIX = ": skipped, it passed before with the same inputs";

export function JobLog({ owner, repo, run, runAttempt, job, head, nav }: Props) {
  const [lines, setLines] = useState<LogLine[]>([]);
  const [done, setDone] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [q, setQ] = useState("");
  const [open, setOpen] = useState<Record<string, boolean>>({});
  const lastSeq = useRef<number | undefined>(undefined);
  // Which job the reads belong to: bumped on every switch, so a read still in flight for the
  // previous job is dropped instead of landing in this one's log.
  const gen = useRef(0);
  const box = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const key = `${run}/${runAttempt}/${job.id}/${job.attempt}`;

  // A different job or attempt starts from nothing.
  useEffect(() => {
    setLines([]);
    setDone(false);
    setError(null);
    setOpen({});
    lastSeq.current = undefined;
    stick.current = true;
    gen.current++;
  }, [key]);

  const jobFinished = !["waiting", "queued", "running"].includes(job.status);

  // Adds lines in order, merging by sequence number: a read and the stream can overlap, and the
  // same line must never show twice.
  const append = useCallback((fresh: LogLine[]) => {
    if (!fresh.length) return;
    const last = fresh[fresh.length - 1].seq;
    if (lastSeq.current === undefined || last > lastSeq.current) lastSeq.current = last;
    setLines((prev) => {
      const top = prev.length ? prev[prev.length - 1].seq : -Infinity;
      const add = fresh.filter((l) => l.seq > top);
      return add.length ? [...prev, ...add] : prev;
    });
  }, []);

  const fetchMore = useCallback(async (): Promise<boolean> => {
    // Read pages until the log is caught up; true when the job's log is complete (or the job
    // changed while reading, which ends this read).
    const mine = gen.current;
    for (let i = 0; i < 20; i++) {
      const page = unwrap(
        await api().GET("/api/v1/repos/{owner}/{repo}/runs/{number}/jobs/{job}/log", {
          // The path takes the job's id (a key like `test (os=linux)` is not unique across attempts).
          params: { path: { owner, repo, number: run, job: job.id }, query: { after: lastSeq.current, limit: 5000 } },
        }),
      );
      if (mine !== gen.current) return true;
      append(page.lines);
      if (page.lines.length < 5000) return page.finished;
    }
    return false;
  }, [owner, repo, run, job.id, append]);

  useEffect(() => {
    // No log exists until a runner has taken the job; the page re-renders when it moves on.
    if (["waiting", "queued", "not_run"].includes(job.status) || (job.status === "cancelled" && !job.started_at)) return;
    let stopped = false;
    let es: EventSource | undefined;
    let timer: number | undefined;
    const mine = gen.current;
    const catchUp = async (): Promise<boolean> => {
      try {
        const complete = await fetchMore();
        if (!stopped) setError(null);
        return complete;
      } catch (e) {
        if (!stopped) setError(messageOf(e));
        return false;
      }
    };
    (async () => {
      if (await catchUp()) {
        if (!stopped) setDone(true);
        return;
      }
      if (stopped) return;
      if (typeof EventSource === "undefined") {
        const poll = async () => {
          if (await catchUp()) {
            if (!stopped) setDone(true);
            return;
          }
          if (!stopped) timer = window.setTimeout(poll, 30_000);
        };
        timer = window.setTimeout(poll, 30_000);
        return;
      }
      const path = `/api/v1/repos/${encodeURIComponent(owner)}/${encodeURIComponent(repo)}/runs/${run}/jobs/${encodeURIComponent(job.id)}/log/stream`;
      es = new EventSource(`${path}?after=${lastSeq.current ?? 0}`, { withCredentials: true });
      es.addEventListener("lines", (ev) => {
        if (stopped || mine !== gen.current) return;
        try {
          append((JSON.parse((ev as MessageEvent).data) as { lines: LogLine[] }).lines);
          setError(null);
        } catch {
          // A malformed event: the next one, or the next catch-up, carries on.
        }
      });
      es.addEventListener("error", () => {
        // EventSource retries a dropped connection by itself; closed means it gave up (the run
        // is gone, or the reader may no longer see it).
        if (!stopped && es?.readyState === EventSource.CLOSED && mine === gen.current) {
          setError("The live log stopped. Reload the page to see the rest.");
        }
      });
      es.addEventListener("finished", () => {
        es?.close();
        if (!stopped && mine === gen.current) setDone(true);
      });
    })();
    return () => {
      stopped = true;
      es?.close();
      window.clearTimeout(timer);
    };
    // Again when the job moves on (queued -> running -> finished), for the last lines.
  }, [fetchMore, append, owner, repo, run, job.id, job.status, job.started_at, key]);

  const groups = useMemo(() => groupLog(lines, job), [lines, job]);

  // Keep the newest line in view while following.
  useEffect(() => {
    const el = box.current;
    if (el && stick.current && !jobFinished) el.scrollTop = el.scrollHeight;
  }, [groups, jobFinished]);

  const needle = q.trim().toLowerCase();
  const isOpen = (g: Group, i: number) =>
    open[g.name + i] ??
    (g.look === "bad" || g.look === "run" || i === groups.length - 1 || (!!needle && g.lines.some((l) => l.text.toLowerCase().includes(needle))));

  const allOpen = groups.length > 0 && groups.every((g, i) => isOpen(g, i));
  const toggleAll = () => setOpen(Object.fromEntries(groups.map((g, i) => [g.name + i, !allOpen])));

  const download = () => {
    const blob = new Blob([lines.map((l) => l.line).join("\n") + "\n"], { type: "text/plain" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = `${repo}-run-${run}-${job.key.replace(/[^\w.-]+/g, "_")}.log`;
    a.click();
    URL.revokeObjectURL(a.href);
  };

  return (
    <>
      <div className="ph">
        {head}
        <div className="acts">
          <label className="search log-q">
            <Ico n="search" />
            <span className="sr-only">Search log</span>
            <input type="search" className="log-search" placeholder="Search log" value={q} onChange={(e) => setQ(e.target.value)} />
          </label>
          <button type="button" className="btn ghost sm" onClick={toggleAll} disabled={!groups.length}>
            {allOpen ? "Collapse all" : "Expand all"}
          </button>
          <button type="button" className="btn ghost sm" onClick={download} disabled={!lines.length}>
            Download
          </button>
        </div>
      </div>
      <div className="cols logcols">
        {nav}
        <section
          className="panel logs"
          data-od-id="job-log"
          ref={box}
          onScroll={(e) => {
            const el = e.currentTarget;
            stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
          }}
        >
          {error ? (
            <p className="log-note err" role="alert">
              {error} Retrying…
            </p>
          ) : null}
          {!groups.length ? <p className="log-note">{emptyNote(job, done)}</p> : null}
          {groups.map((g, i) => {
            const o = isOpen(g, i);
            const cached = g.time === "cached";
            return (
              <div key={g.name + i} className={["lg", cached ? "lc" : "", o ? "open" : ""].filter(Boolean).join(" ")}>
                <button type="button" className="lg-h" aria-expanded={o} onClick={() => setOpen((s) => ({ ...s, [g.name + i]: !o }))}>
                  <Ico n="chevR" />
                  <St kind={cached ? "cached" : KIND[g.look]} />
                  <span className="ell">{g.name}</span>
                  {cached ? <em className="pill cached">cached · not run</em> : null}
                  <span className="t">{cached ? "" : g.time}</span>
                </button>
                {o ? (
                  <pre className="lg-b">
                    {g.lines.map((l) => (
                      <span key={l.n} className={`cl ${lineClass(l.text)}`.trim()}>
                        <b>{l.n}</b>
                        <span>{mark(l.text, needle)}</span>
                      </span>
                    ))}
                  </pre>
                ) : null}
              </div>
            );
          })}
          {!jobFinished && groups.length ? (
            <p className="log-note">
              <span className="ping" aria-hidden="true" /> Following the log…
            </p>
          ) : null}
        </section>
      </div>
    </>
  );
}

function emptyNote(job: Job, done: boolean): string {
  switch (job.status) {
    case "waiting":
      return `Waiting for ${job.needs.length ? job.needs.join(", ") : "the jobs it needs"} to pass.`;
    case "queued":
      return "Queued: waiting for a runner that has every label this job asks for.";
    case "not_run":
      return job.error ?? "This job did not run: a job it needs did not pass.";
    case "cancelled":
      return job.started_at ? "Cancelled before it wrote anything." : "Cancelled before it started.";
    default:
      return done || !["running"].includes(job.status) ? (job.error ?? "This job wrote no log.") : "Starting…";
  }
}

/** Splits the flat log into the runner's steps; lines before the first step are set-up. */
export function groupLog(lines: LogLine[], job: Job): Group[] {
  const out: Group[] = [];
  const outcomes = new Map<string, string>();
  let cur: Group | null = null;
  lines.forEach((l, i) => {
    const text = l.line;
    if (text.startsWith(END)) {
      const m = /^■ (.*): (\w+)/.exec(text);
      if (m) outcomes.set(m[1], m[2]);
      // The runner writes every outcome at the end of the job, after the last step.
      // Put a non-passing outcome on the step it names. A command that prints nothing
      // (`exit 1`) would otherwise open an empty panel. Passing steps stay as they were.
      if (m && m[2] !== "passed" && m[2] !== "cached") {
        const group = out.find((g) => g.name === m[1]);
        if (group) group.lines.push({ n: i + 1, text });
      }
      return;
    }
    if (text.startsWith(START)) {
      let name = text.slice(START.length);
      const cached = name.endsWith(CACHED_SUFFIX);
      if (cached) name = name.slice(0, -CACHED_SUFFIX.length);
      cur = { name, lines: [], look: cached ? "ok" : "run", time: cached ? "cached" : "", setup: false };
      out.push(cur);
      if (cached) cur.lines.push({ n: i + 1, text: "Skipped: it passed before with the same inputs." });
      return;
    }
    if (!cur) {
      cur = { name: "Set up job", lines: [], look: "ok", time: "", setup: true };
      out.push(cur);
    }
    cur.lines.push({ n: i + 1, text });
  });
  const steps = new Map(job.steps.map((s) => [s.name, s]));
  const running = !["passed", "cached", "failed", "cancelled", "not_run"].includes(job.status);
  out.forEach((g, i) => {
    if (g.time === "cached") return;
    const s = steps.get(g.name);
    const word = s?.outcome ?? outcomes.get(g.name);
    if (word) {
      g.look = lookOf(word === "timed" ? "timed_out" : word);
      g.time = s ? stepTime(s) : word;
    } else if (g.setup) {
      g.look = out.length > 1 || !running ? "ok" : "run";
    } else {
      g.look = running && i === out.length - 1 ? "run" : job.status === "failed" && i === out.length - 1 ? "bad" : "ok";
    }
  });
  return out;
}

function lineClass(text: string): string {
  if (/^\$ /.test(text)) return "cmd";
  if (/^(error|fatal|panicked|FAIL|✗)|\berror(\[E\d+\])?:/i.test(text)) return "err";
  if (/^\(lorx-runner:/.test(text)) return "err";
  return "";
}

function mark(text: string, needle: string): React.ReactNode {
  if (!needle) return text;
  const lower = text.toLowerCase();
  const parts: React.ReactNode[] = [];
  let at = 0;
  for (let i = lower.indexOf(needle); i >= 0; i = lower.indexOf(needle, at)) {
    parts.push(text.slice(at, i), <mark key={i}>{text.slice(i, i + needle.length)}</mark>);
    at = i + needle.length;
  }
  parts.push(text.slice(at));
  return parts;
}
