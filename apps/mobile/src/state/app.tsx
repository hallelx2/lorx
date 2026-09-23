// App-wide state the design keeps in sessionStorage: inbox unread count and the live ci #319 run.
import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";

/** ci #319 on feat/dag: six jobs over 84 s, already 31 s in when the app opens (design: mobile.js). */
export const RUN_JOBS = ["plan", "build", "lint", "test (linux)", "test (macos)", "e2e"] as const;
export const RUN_DURATION = 84_000;

type Run = { start: number; done: boolean; cancelled: number | null; dismissed: boolean };
/** Change request #42's review state (the design keeps it in sessionStorage as lorx-m-cr42). */
export type Cr42 = { resolved: string[]; applied: string[]; viewed: number[]; review: null | "Approved" | "Commented" | "Changes requested"; rtext: string; merged: boolean; autoMerge: boolean };
type AppState = {
  unread: number;
  setUnread: (n: number) => void;
  run: Run;
  progress: number;
  restartRun: () => void;
  cancelRun: () => void;
  markRunDone: () => void;
  dismissRun: () => void;
  cr: Cr42;
  setCr: (f: (c: Cr42) => Cr42) => void;
  session: Record<string, unknown>;
  /** Stable; takes an updater so back-to-back writes compose. */
  setSession: (key: string, next: (prev: unknown) => unknown) => void;
};

const Ctx = createContext<AppState | null>(null);

export function AppStateProvider({ children }: { children: ReactNode }) {
  const [unread, setUnread] = useState(5);
  const [run, setRun] = useState<Run>(() => ({ start: Date.now() - 31_000, done: false, cancelled: null, dismissed: false }));
  const [now, setNow] = useState(() => Date.now());
  const [session, setSessionState] = useState<Record<string, unknown>>({});
  const setSession = useCallback((key: string, next: (prev: unknown) => unknown) => setSessionState((s) => ({ ...s, [key]: next(s[key]) })), []);
  const [cr, setCrState] = useState<Cr42>({ resolved: [], applied: [], viewed: [], review: null, rtext: "", merged: false, autoMerge: false });
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(t);
  }, []);
  const progress = run.cancelled ?? Math.min(1, (now - run.start) / RUN_DURATION);
  // stable actions: the value object changes every tick, these must not (timers depend on them)
  const restartRun = useCallback(() => setRun({ start: Date.now(), done: false, cancelled: null, dismissed: false }), []);
  // a run that already finished stays passed: the cancel sheet can outlive the last job
  const cancelRun = useCallback(() => setRun((r) => (r.done || Date.now() - r.start >= RUN_DURATION ? r : { ...r, cancelled: (Date.now() - r.start) / RUN_DURATION, dismissed: true })), []);
  const markRunDone = useCallback(() => setRun((r) => ({ ...r, done: true })), []);
  const dismissRun = useCallback(() => setRun((r) => ({ ...r, dismissed: true })), []);
  const setCr = useCallback((f: (c: Cr42) => Cr42) => setCrState(f), []);
  const value = useMemo<AppState>(
    () => ({
      unread,
      setUnread,
      run,
      progress,
      restartRun,
      cancelRun,
      markRunDone,
      dismissRun,
      cr,
      setCr,
      session,
      setSession,
    }),
    [unread, run, progress, cr, session, setSession, restartRun, cancelRun, markRunDone, dismissRun, setCr],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useApp() {
  const v = useContext(Ctx);
  if (!v) throw new Error("useApp outside AppStateProvider");
  return v;
}

/** The job the run is on, and a label, as the design's Live Activity paints them. */
export function runSnapshot(progress: number) {
  const done = progress >= 1;
  const k = Math.min(RUN_JOBS.length - 1, Math.floor(progress * RUN_JOBS.length));
  return {
    done,
    pct: Math.round(progress * 100),
    current: k,
    label: done ? `${RUN_JOBS.length} jobs passed in 1m 24s` : `${k} of ${RUN_JOBS.length} jobs · ${RUN_JOBS[k]}`,
  };
}

/** State that survives leaving a screen and coming back, like the design's sessionStorage.
 *  `init` runs once per key; the setter is stable and accepts an updater. */
export function useSession<T>(key: string, init: () => T): [T, (next: T | ((prev: T) => T)) => void] {
  const { session, setSession } = useApp();
  // first visit: the initial value is fixed at mount, so a time-based init does not drift between renders
  const [first] = useState(() => (key in session ? undefined : init()));
  const value = (key in session ? session[key] : first) as T;
  const set = useCallback(
    (next: T | ((prev: T) => T)) =>
      setSession(key, (prev) => {
        const base = (prev === undefined ? first : prev) as T;
        return typeof next === "function" ? (next as (p: T) => T)(base) : next;
      }),
    [key, first, setSession],
  );
  return [value, set];
}
