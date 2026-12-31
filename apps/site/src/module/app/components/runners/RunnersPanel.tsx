"use client";

// Runners (HAL-1612), live on /api/v1/user/runners and /api/v1/repos/{owner}/{repo}/runners, in
// the dashboard design's runners screen: a table, the routing, and "Add a runner" beside them.
// A runner is a machine running `bit runner run`: it takes the jobs of its account's
// repositories, or of one repository, that ask for labels it has. Registering one takes a
// one-time token (step-up), shown once in the panel with the commands to use it; the panel
// then watches the list until the new runner checks in.
//
// The design's managed runners and shared cache are not here: neither exists yet.

import { useCallback, useEffect, useRef, useState } from "react";
import { useRouter } from "next/navigation";
import type { components } from "@lorx/api";
import { api, LorxApiError, unwrap } from "@/lib/api";
import { toast } from "@/module/site/behaviors/site";
import { RunnersArt } from "../Art";
import { Ico } from "../Ico";
import { send } from "@/module/cr/client/mutate";
import { useConfirm } from "../account/Confirm";
import { exact, relative, useNow } from "../account/format";

export type Runner = components["schemas"]["RunnerOut"];
export type Loaded<T> = { ok: true; data: T } | { ok: false; message: string; requestId: string };
export type RunnerScope = { kind: "account" } | { kind: "repo"; owner: string; repo: string };

type Os = "linux" | "macos" | "windows";
const OS: [Os, string][] = [
  ["linux", "Linux"],
  ["macos", "macOS"],
  ["windows", "Windows"],
];
const INSTALL: Record<Os, string> = {
  linux: "curl -fsSL https://bit.lorx.space/install.sh | sh",
  macos: "curl -fsSL https://bit.lorx.space/install.sh | sh",
  windows: "irm https://bit.lorx.space/install.ps1 | iex",
};
/** The labels every runner gets from its machine, which say nothing about routing. */
const IMPLIED = new Set(["linux", "macos", "windows", "x64", "arm64"]);

const errMsg = (e: unknown) => (e instanceof LorxApiError ? e.message : "Couldn't reach Lorx. Try again.");
/** Closing the password prompt: nothing happened, and nothing needs saying. */
const cancelled = (e: unknown) => e instanceof LorxApiError && e.code === "step_up_cancelled";

function status(r: Runner, now: number): { text: string; dot: string; off: boolean } {
  switch (r.state) {
    case "busy":
      return { text: "Running a job", dot: "run", off: false };
    case "idle":
      return { text: "Idle", dot: "ok", off: false };
    case "draining":
      return { text: r.job_id ? "Draining: finishing its job" : "Draining", dot: r.job_id ? "run" : "", off: false };
    default:
      return {
        text: `${r.last_seen_at ? `Offline, last seen ${relative(r.last_seen_at, now)}` : "Offline"}${r.draining ? " · draining" : ""}`,
        dot: "",
        off: true,
      };
  }
}

function Cmd({ text, n }: { text: string; n: number }) {
  return (
    <div className="code" style={{ fontSize: 11.5 }}>
      <span className="p">$</span>
      <span className="v" data-c={n} title={text}>
        {text}
      </span>
      <button type="button" className="cp" data-copy={text} data-copy-msg="Command copied.">
        Copy
      </button>
    </div>
  );
}

export function RunnersPanel({
  scope,
  runners,
  manage,
  now: serverNow,
}: {
  scope: RunnerScope;
  runners: Loaded<Runner[]>;
  /** Whether the viewer can drain and remove these runners (their owner). */
  manage: boolean;
  now: number;
}) {
  const router = useRouter();
  const now = useNow(serverNow);
  const [confirmNode, confirm] = useConfirm();
  const [items, setItems] = useState<Runner[]>(runners.ok ? runners.data : []);
  useEffect(() => setItems(runners.ok ? runners.data : []), [runners]);

  const refresh = useCallback(async (): Promise<Runner[] | null> => {
    const res =
      scope.kind === "account"
        ? await api().GET("/api/v1/user/runners")
        : await api().GET("/api/v1/repos/{owner}/{repo}/runners", { params: { path: { owner: scope.owner, repo: scope.repo } } });
    if (!res.data) return null;
    setItems(res.data.items);
    return res.data.items;
  }, [scope]);

  // the "Add a runner" panel
  const [os, setOs] = useState<Os>("linux");
  const [reg, setReg] = useState<{ command: string; expiresAt: string } | null>(null);
  const [connected, setConnected] = useState<Runner | null>(null);
  const [asking, setAsking] = useState(false);
  const before = useRef<Set<string>>(new Set());

  const register = async () => {
    setAsking(true);
    try {
      const made = await send((headers) =>
        scope.kind === "account"
          ? api().POST("/api/v1/user/runners/registration-token", { headers })
          : api().POST("/api/v1/repos/{owner}/{repo}/runners/registration-token", { params: { path: { owner: scope.owner, repo: scope.repo } }, headers }),
      );
      before.current = new Set(items.map((r) => r.id));
      setConnected(null);
      setReg({ command: made.command, expiresAt: made.expires_at });
    } catch (e) {
      if (!cancelled(e)) toast(errMsg(e));
    } finally {
      setAsking(false);
    }
  };

  // While the token is on screen, watch for the runner that token registers.
  useEffect(() => {
    if (!reg || connected) return;
    let stop = false;
    const tick = async () => {
      if (stop) return;
      const list = await refresh().catch(() => null);
      const fresh = list?.find((r) => !before.current.has(r.id));
      if (fresh) {
        setConnected(fresh);
        router.refresh();
      } else if (!stop) timer = window.setTimeout(tick, 3000);
    };
    let timer = window.setTimeout(tick, 3000);
    return () => {
      stop = true;
      window.clearTimeout(timer);
    };
  }, [reg, connected, refresh, router]);

  // The token is shown once: forget it when they are done with it.
  const finish = () => {
    setReg(null);
    setConnected(null);
  };

  const drain = async (r: Runner) => {
    const draining = !r.draining;
    try {
      const updated = unwrap(await api().POST("/api/v1/user/runners/{id}/drain", { params: { path: { id: r.id } }, body: { draining } }));
      setItems((xs) => xs.map((x) => (x.id === r.id ? updated : x)));
      toast(draining ? `${r.name} will finish its job and take no more.` : `${r.name} is taking jobs again.`);
    } catch (e) {
      toast(errMsg(e));
    }
  };

  const remove = async (r: Runner) => {
    const yes = await confirm({
      title: `Remove ${r.name}?`,
      body: r.job_id
        ? "Its credential stops working now, and the job it is running goes back in the queue for another runner. To add it again, register it with a new token."
        : "Its credential stops working now. To add it again, register it with a new token.",
      yes: "Remove runner",
    });
    if (!yes) return;
    try {
      unwrap(await api().DELETE("/api/v1/user/runners/{id}", { params: { path: { id: r.id } } }));
      setItems((xs) => xs.filter((x) => x.id !== r.id));
      toast(`Removed ${r.name}. Its credential no longer works.`);
    } catch (e) {
      toast(errMsg(e));
    }
  };

  // Routing, from the labels these runners have: a job's `runner:` labels must all be on a
  // runner for it to take the job.
  const byLabel = new Map<string, Runner[]>();
  for (const r of items) for (const l of r.labels) if (!IMPLIED.has(l)) byLabel.set(l, [...(byLabel.get(l) ?? []), r]);
  const online = (rs: Runner[]) => rs.filter((r) => r.state !== "offline");
  const names = (rs: Runner[]) => (rs.length > 3 ? `${rs.slice(0, 3).map((r) => r.name).join(", ")} and ${rs.length - 3} more` : rs.map((r) => r.name).join(", "));

  const up = online(items).length;
  const step = (done: boolean, cur: boolean) => (done ? "done" : cur ? "cur" : undefined);

  const table = !runners.ok ? (
    <div className="none" data-load-error="">
      <b>Couldn&apos;t load the runners</b>
      {runners.message}
      {runners.requestId ? ` (reference ${runners.requestId})` : ""}
    </div>
  ) : items.length === 0 ? (
    <div className="none" data-no-runners="">
      <b>No runners yet</b>
      Register a machine and it starts taking this {scope.kind === "account" ? "account's" : "repository's"} jobs. Until one checks in, jobs wait in the queue.
    </div>
  ) : (
    <div className="ledger-w runners-w">
      <table className="ledger">
        <thead>
          <tr>
            <th style={{ width: 36 }}>
              <span className="sr-only">State</span>
            </th>
            <th>Runner</th>
            <th>Status</th>
            <th className="hide-m">Version</th>
            <th className="hide-m" style={{ textAlign: "right" }}>
              Seen
            </th>
            {manage ? (
              <th style={{ width: 44 }}>
                <span className="sr-only">Actions</span>
              </th>
            ) : null}
          </tr>
        </thead>
        <tbody data-runners="">
          {items.map((r) => {
            const st = status(r, now);
            return (
              <tr key={r.id} data-runner={r.name}>
                <td>
                  <span className={st.off ? "dot off" : r.job_id ? "dot busy" : "dot"} />
                </td>
                <td className="t">
                  {r.name}
                  <div className="m" title={`Added ${exact(r.created_at)}`}>
                    {r.labels.join(" · ")}
                    {scope.kind === "repo" && r.scope === "account" ? " · account runner" : ""}
                  </div>
                </td>
                <td className="m" data-state={r.state}>
                  {st.text}
                </td>
                <td className="m hide-m">{r.version ? `bit ${r.version.replace(/^bit\s+/, "")}` : "?"}</td>
                <td className="num faint hide-m" title={r.last_seen_at ? exact(r.last_seen_at) : undefined}>
                  {st.off ? (r.last_seen_at ? relative(r.last_seen_at, now).replace(/ ago$/, "") : "never") : "now"}
                </td>
                {manage ? (
                  <td>
                    <div className="dd">
                      <button type="button" className="iconbtn" data-dd={`rn-${r.id}`} aria-expanded="false" aria-label={`Actions for ${r.name}`}>
                        <Ico n="dots" />
                      </button>
                      <div className="menu" id={`rn-${r.id}`} hidden>
                        <button type="button" className="mi" data-drain={r.name} onClick={() => drain(r)}>
                          <Ico n="stop" />
                          <span>
                            {r.draining ? "Resume" : "Drain"}
                            <small>{r.draining ? "take jobs again" : "finish its job, take no more"}</small>
                          </span>
                        </button>
                        <button type="button" className="mi" data-rm={r.name} onClick={() => remove(r)}>
                          <Ico n="trash" />
                          Remove
                        </button>
                      </div>
                    </div>
                  </td>
                ) : null}
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );

  return (
    <div className={scope.kind === "account" ? "cols w420" : "stack"}>
      <div className="stack">
        <section className="panel" data-od-id="own-runners">
          <div className="panel-h">
            <h2>{scope.kind === "account" ? "Your runners" : "Runners for this repository"}</h2>
            {items.length ? (
              <div className="r">
                <span className="mono">
                  {up} of {items.length} online
                </span>
              </div>
            ) : null}
          </div>
          {table}
        </section>
        <section className="panel" data-od-id="routing">
          <div className="panel-h">
            <h2>Routing</h2>
            <div className="r">
              from <code>runner:</code> in your workflows
            </div>
          </div>
          {[...byLabel].map(([label, rs]) => (
            <div className="mainrow" key={label}>
              <span className="nm">
                Jobs with <code>runner: {label}</code>
              </span>
              <span className={online(rs).length ? "m" : "m bad-t"}>{online(rs).length ? names(online(rs)) : `${names(rs)}, offline: they wait`}</span>
            </div>
          ))}
          <div className="mainrow">
            <span className="nm">Jobs with no label</span>
            <span className={up ? "m" : "m bad-t"}>{up ? "any idle runner here" : "no runner online: they wait"}</span>
          </div>
        </section>
      </div>
      <section className="panel raised" id="reg" data-od-id="add-runner">
        <div className="panel-h">
          <Ico n="plus" />
          <h2>Add a runner</h2>
          <div className="r seg" role="group" aria-label="Operating system" data-os="">
            {OS.map(([o, label]) => (
              <button key={o} type="button" className={os === o ? "on" : undefined} aria-pressed={os === o} data-o={o} onClick={() => setOs(o)}>
                {label}
              </button>
            ))}
          </div>
        </div>
        <div style={{ padding: "6px 22px 0" }}>
          <RunnersArt />
        </div>
        <ol className="nsteps">
          <li className={step(!!reg, !reg)}>
            <p className="nt">Mint a one-time token</p>
            {reg ? (
              <div className="tok">
                <code>in the command below</code>
                <span className="mono">expires {relative(reg.expiresAt, now)}</span>
              </div>
            ) : (
              <button type="button" className="btn pri sm" onClick={register} disabled={asking} data-reg-open="">
                <Ico n="key" />
                {asking ? "Getting a token…" : "Get a token"}
              </button>
            )}
          </li>
          <li className={step(!!connected, !!reg && !connected)}>
            <p className="nt">Run this on the machine</p>
            <div className="cmds">
              <Cmd n={1} text={INSTALL[os]} />
              {reg ? <Cmd n={2} text={reg.command} /> : null}
              <Cmd n={3} text="bit runner run" />
            </div>
          </li>
          <li className={step(!!connected, false)}>
            <p className="nt">Wait for it to connect</p>
            <p className="wait" data-wait="" role="status">
              {connected ? (
                <span data-wait-t="">
                  {connected.name} is connected ({connected.labels.join(", ")}).{" "}
                  <button type="button" className="lnk" onClick={finish}>
                    Done
                  </button>
                </span>
              ) : reg ? (
                <>
                  <span className="ping" />
                  <span data-wait-t="">Listening for the runner…</span>
                </>
              ) : (
                <span data-wait-t="">Starts once you have a token.</span>
              )}
            </p>
          </li>
        </ol>
      </section>
      {confirmNode}
    </div>
  );
}
