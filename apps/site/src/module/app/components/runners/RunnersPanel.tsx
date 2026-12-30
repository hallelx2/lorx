"use client";

// Runners (HAL-1612), live on /api/v1/user/runners and /api/v1/repos/{owner}/{repo}/runners, in
// the design's markup (design-source/site/settings-runners.html, CSS ../../styles/settings-runners).
// A runner is a machine running `bit runner run`: it takes the jobs of its account's
// repositories, or of one repository, that ask for labels it has. Registering one takes a
// one-time token (step-up), shown once in the dialog with the commands to use it; the dialog
// then watches the list until the new runner checks in.
//
// The design's hosted pool and microVM images are not here: Lorx runs no hosted runners yet, and
// a page that showed their numbers would be making them up.

import { useCallback, useEffect, useRef, useState } from "react";
import { useRouter } from "next/navigation";
import type { components } from "@lorx/api";
import { api, LorxApiError, unwrap } from "@/lib/api";
import { toast } from "@/module/site/behaviors/site";
import { Icon } from "@/module/app/components/Icon";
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
    <div className="cmd">
      <span data-c={n}>{text}</span>
      <button type="button" className="icon-btn sm" data-copy={text} data-copy-msg="Command copied." aria-label="Copy">
        <Icon id="d-copy" />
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

  // the register dialog
  const dialog = useRef<HTMLDialogElement>(null);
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
      dialog.current?.showModal();
    } catch (e) {
      if (!cancelled(e)) toast(errMsg(e));
    } finally {
      setAsking(false);
    }
  };

  // While the dialog is open, watch for the runner that token registers.
  useEffect(() => {
    if (!reg || connected) return;
    let stop = false;
    const tick = async () => {
      if (stop || !dialog.current?.open) return;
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

  const closeDialog = () => {
    dialog.current?.close();
    // The token is shown once: forget it with the dialog.
    setReg(null);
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

  return (
    <>
      <div className="ph">
        <div>
          <h1>Runners</h1>
          <p>
            {scope.kind === "account"
              ? "Machines that run CI for every repository you own. A runner is any computer with bit on it: jobs queue on Lorx, and it takes the ones that ask for labels it has."
              : `Machines that run CI for ${scope.owner}/${scope.repo}: its own, and the runners on ${scope.owner}'s account.`}
          </p>
        </div>
        <div className="acts">
          <button className="btn btn-dark btn-s" onClick={register} disabled={asking} data-reg-open="">
            <Icon id="d-plus" />
            {asking ? "Getting a token…" : "Register a runner"}
          </button>
        </div>
      </div>

      <section className="box" data-od-id="own-runners">
        <div className="box-h">
          {scope.kind === "account" ? "Your runners" : "Runners for this repository"}
          <span className="count">{items.length}</span>
          <span className="more">Free on every plan</span>
        </div>
        {!runners.ok ? (
          <div className="empty" data-load-error="">
            <b>Couldn&apos;t load the runners</b>
            {runners.message}
            {runners.requestId ? ` (reference ${runners.requestId})` : ""}
          </div>
        ) : items.length === 0 ? (
          <div className="empty" data-no-runners="">
            <b>No runners yet</b>
            Register a machine and it starts taking this {scope.kind === "account" ? "account's" : "repository's"} jobs. Until one checks in, jobs wait in the queue.
          </div>
        ) : (
          <table className="tbl">
            <thead>
              <tr>
                <th>Runner</th>
                <th className="col-labels">Labels</th>
                <th>Status</th>
                <th className="hide-m">Version</th>
                <th></th>
              </tr>
            </thead>
            <tbody data-runners="">
              {items.map((r) => {
                const st = status(r, now);
                const tags = r.labels.map((t) => <code key={t}>{t}</code>);
                return (
                  <tr key={r.id} data-runner={r.name}>
                    <td>
                      <div className="rn">
                        <Icon id="i-runner" />
                        <div>
                          <code>{r.name}</code>
                          <small title={exact(r.created_at)}>
                            {scope.kind === "repo" && r.scope === "account" ? "account runner · " : ""}
                            added {relative(r.created_at, now)}
                            {r.os ? ` · ${r.os} ${r.arch}` : ""}
                          </small>
                          <div className="tags tags-in">{tags}</div>
                        </div>
                      </div>
                    </td>
                    <td className="col-labels">
                      <div className="tags">{tags}</div>
                    </td>
                    <td>
                      <span className={`st${st.off ? " off" : ""}`} data-state={r.state}>
                        <span className={`st-dot ${st.dot}`}></span>
                        {st.text}
                      </span>
                    </td>
                    <td className="hide-m">
                      <code style={{ fontSize: "12.5px" }}>{r.version || "?"}</code>
                    </td>
                    <td className="r">
                      {manage ? (
                        <div className="dd" style={{ display: "inline-block" }}>
                          <button className="icon-btn sm" data-dd={`rn-${r.id}`} aria-label={`Actions for ${r.name}`}>
                            <Icon id="d-dots" />
                          </button>
                          <div className="menu" id={`rn-${r.id}`} hidden>
                            <button className="mi" data-drain={r.name} onClick={() => drain(r)}>
                              <Icon id="d-stop" />
                              {r.draining ? "Resume" : "Drain"}
                              <small style={{ marginLeft: "auto" }}>{r.draining ? "take jobs again" : "finish, take no more"}</small>
                            </button>
                            <button className="mi" data-rm={r.name} onClick={() => remove(r)}>
                              <Icon id="d-trash" />
                              Remove
                            </button>
                          </div>
                        </div>
                      ) : null}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </section>

      <section className="box" data-od-id="routing">
        <div className="box-h">
          Routing
          <span className="more">
            From <code>runner:</code> in .lorx/actions/*.yml
          </span>
        </div>
        <div className="rows">
          <div className="route">
            <span>
              Jobs with no <code>runner</code>
            </span>
            <Icon id="i-right" />
            <span className={online(items).length ? undefined : "bad-t"}>
              {online(items).length ? `Any runner here · ${online(items).length} online` : "No runner online: jobs will wait"}
            </span>
          </div>
          {[...byLabel].map(([label, rs]) => (
            <div className="route" key={label}>
              <span>
                <code>runner: {label}</code>
              </span>
              <Icon id="i-right" />
              <span className={online(rs).length ? undefined : "bad-t"}>
                {online(rs).length ? `${names(rs)} · ${rs.length} runner${rs.length === 1 ? "" : "s"}` : `${names(rs)} · offline, jobs will wait`}
              </span>
            </div>
          ))}
        </div>
      </section>

      <dialog className="modal" id="reg" ref={dialog} aria-labelledby="rg-t" style={{ width: "min(620px,calc(100% - 32px))" }} onClose={() => setReg(null)}>
        <div className="modal-h">
          <h2 id="rg-t">Register a runner</h2>
          <button type="button" className="icon-btn sm" onClick={closeDialog} aria-label="Close">
            <Icon id="d-x" />
          </button>
        </div>
        <div className="modal-b">
          <div className="seg2" role="tablist" aria-label="Operating system" data-os="">
            {OS.map(([o, label]) => (
              <button key={o} role="tab" aria-selected={os === o} data-o={o} onClick={() => setOs(o)}>
                {label}
              </button>
            ))}
          </div>
          <div className="steps">
            <div>
              <span>
                <b>Install bit</b> <span className="muted" style={{ fontSize: "13px" }}>· skip if it&apos;s there</span>
                <Cmd n={1} text={INSTALL[os]} />
              </span>
            </div>
            <div>
              <span>
                <b>Register it with this one-time token</b>{" "}
                <span className="muted" style={{ fontSize: "13px" }}>
                  · expires {reg ? relative(reg.expiresAt, now) : "in 1 hour"}
                </span>
                <Cmd n={2} text={reg?.command ?? ""} />
              </span>
            </div>
            <div>
              <span>
                <b>Start it</b>
                <Cmd n={3} text="bit runner run" />
              </span>
            </div>
          </div>
          <div className={`wait${connected ? " ok" : ""}`} data-wait="">
            <Icon id={connected ? "d-okc" : "d-run"} />
            <span data-wait-t="">
              {connected
                ? `Connected: ${connected.name} (${connected.labels.join(", ")}). It will pick up the next matching job.`
                : "Waiting for the runner to connect…"}
            </span>
          </div>
        </div>
        <div className="modal-f">
          <button type="button" className="btn btn-ghost btn-s" onClick={closeDialog}>
            {connected ? "Done" : "Close"}
          </button>
        </div>
      </dialog>
      {confirmNode}
    </>
  );
}
