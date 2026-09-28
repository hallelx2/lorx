"use client";
// The buttons that change runs: start a workflow, cancel a run, re-run it (all jobs, or only
// the failed ones and what needs them). Each goes through `send` (CSRF and step-up in one
// place), then the page re-renders on the server with the new state, or opens the new run.
import { useRouter } from "next/navigation";
import { useState } from "react";
import { runPath } from "@/lib/paths";
import { api, messageOf, send } from "@/module/cr/client/mutate";

type Base = { owner: string; repo: string };

function useAct() {
  const router = useRouter();
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const act = async (name: string, fn: () => Promise<string | void>) => {
    setBusy(name);
    setError(null);
    try {
      const to = await fn();
      if (to) router.push(to);
      else router.refresh();
    } catch (e) {
      setError(messageOf(e));
    } finally {
      setBusy(null);
    }
  };
  return { busy, error, act };
}

const Err = ({ error }: { error: string | null }) =>
  error ? (
    <p className="act-err" role="alert">
      {error}
    </p>
  ) : null;

/** "Run <workflow> on <branch>": starts every job a push would run, now. */
export function RunNow({ owner, repo, workflow, branch, label, dark }: Base & { workflow?: string; branch: string; label?: string; dark?: boolean }) {
  const { busy, error, act } = useAct();
  const start = () =>
    act("run", async () => {
      const res = await send((headers) =>
        api().POST("/api/v1/repos/{owner}/{repo}/runs", {
          params: { path: { owner, repo } },
          headers,
          body: { ref: branch, workflow: workflow ?? null },
        }),
      );
      const first = res.items[0];
      return first ? runPath(owner, repo, first.number) : undefined;
    });
  return (
    <span className="act-wrap">
      <button className={`btn ${dark ? "btn-dark" : "btn-ghost"} btn-s`} onClick={start} disabled={busy !== null}>
        <svg>
          <use href="#i-play" />
        </svg>
        {busy ? "Starting…" : (label ?? `Run ${workflow ?? "workflows"} on ${branch}`)}
      </button>
      <Err error={error} />
    </span>
  );
}

/** Cancel, Re-run failed jobs and Re-run all jobs, for one run. */
export function RunControls({ owner, repo, run, status, hasFailed }: Base & { run: number; status: string; hasFailed: boolean }) {
  const { busy, error, act } = useAct();
  const live = ["queued", "running"].includes(status);
  const cancel = () =>
    act("cancel", async () => {
      await send((headers) =>
        api().POST("/api/v1/repos/{owner}/{repo}/runs/{number}/cancel", { params: { path: { owner, repo, number: run } }, headers }),
      );
    });
  const rerun = (failedOnly: boolean) =>
    act(failedOnly ? "failed" : "all", async () => {
      await send((headers) =>
        api().POST("/api/v1/repos/{owner}/{repo}/runs/{number}/rerun", {
          params: { path: { owner, repo, number: run } },
          headers,
          body: { failed_only: failedOnly },
        }),
      );
    });
  return (
    <div className="acts">
      {live ? (
        <button className="btn btn-ghost btn-s" onClick={cancel} disabled={busy !== null}>
          <svg>
            <use href="#d-stop" />
          </svg>
          {busy === "cancel" ? "Cancelling…" : "Cancel run"}
        </button>
      ) : (
        <>
          {hasFailed ? (
            <button className="btn btn-ghost btn-s" onClick={() => rerun(true)} disabled={busy !== null}>
              <svg>
                <use href="#d-rerun" />
              </svg>
              {busy === "failed" ? "Starting…" : "Re-run failed jobs"}
            </button>
          ) : null}
          {status !== "error" ? (
            <button className="btn btn-dark btn-s" onClick={() => rerun(false)} disabled={busy !== null}>
              <svg>
                <use href="#d-rerun" />
              </svg>
              {busy === "all" ? "Starting…" : "Re-run all jobs"}
            </button>
          ) : null}
        </>
      )}
      <Err error={error} />
    </div>
  );
}

/** A run row's menu items: the same actions, from the list. */
export function RowMenuActions({ owner, repo, run, status }: Base & { run: number; status: string }) {
  const { busy, error, act } = useAct();
  const post = (path: "cancel" | "rerun", failedOnly = false) =>
    act(path, async () => {
      if (path === "cancel") {
        await send((headers) =>
          api().POST("/api/v1/repos/{owner}/{repo}/runs/{number}/cancel", { params: { path: { owner, repo, number: run } }, headers }),
        );
      } else {
        await send((headers) =>
          api().POST("/api/v1/repos/{owner}/{repo}/runs/{number}/rerun", {
            params: { path: { owner, repo, number: run } },
            headers,
            body: { failed_only: failedOnly },
          }),
        );
      }
    });
  const copy = () => {
    void navigator.clipboard?.writeText(new URL(runPath(owner, repo, run), location.href).toString());
  };
  return (
    <>
      {["queued", "running"].includes(status) ? (
        <button className="mi" onClick={() => post("cancel")} disabled={busy !== null}>
          <svg>
            <use href="#d-stop" />
          </svg>
          Cancel run
        </button>
      ) : status !== "error" ? (
        <>
          <button className="mi" onClick={() => post("rerun")} disabled={busy !== null}>
            <svg>
              <use href="#d-rerun" />
            </svg>
            Re-run all jobs
          </button>
          {status === "failed" ? (
            <button className="mi" onClick={() => post("rerun", true)} disabled={busy !== null}>
              <svg>
                <use href="#d-rerun" />
              </svg>
              Re-run failed jobs
            </button>
          ) : null}
        </>
      ) : null}
      <button className="mi" onClick={copy}>
        <svg>
          <use href="#d-link" />
        </svg>
        Copy link
      </button>
      {error ? (
        <p className="act-err" role="alert" style={{ padding: "6px 12px" }}>
          {error}
        </p>
      ) : null}
    </>
  );
}
