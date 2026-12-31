"use client";
// Deletes the repository after its name is typed out and the password confirmed.
import { useRouter } from "next/navigation";
import { useRef, useState } from "react";
import { Ico } from "@/module/app/components/Ico";
import { api, LorxApiError, messageOf, send } from "@/module/cr/client/mutate";

export function DeleteRepo({ owner, repo }: { owner: string; repo: string }) {
  const router = useRouter();
  const dialog = useRef<HTMLDialogElement>(null);
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const go = async (e: React.FormEvent) => {
    e.preventDefault();
    if (typed !== repo) return;
    setBusy(true);
    setErr(null);
    try {
      await send((headers) => api().DELETE("/api/v1/repos/{owner}/{repo}", { params: { path: { owner, repo } }, headers }));
      router.push("/dashboard/repositories");
      router.refresh();
    } catch (x) {
      if (!(x instanceof LorxApiError && x.code === "step_up_cancelled")) setErr(messageOf(x));
      setBusy(false);
    }
  };
  return (
    <>
      <button
        type="button"
        className="btn danger sm"
        data-delete-repo=""
        onClick={() => {
          setTyped("");
          setErr(null);
          dialog.current?.showModal();
        }}
      >
        Delete
      </button>
      <dialog className="modal" ref={dialog} aria-labelledby="del-t">
        <form onSubmit={go}>
          <div className="modal-h">
            <h2 id="del-t">Delete {repo}?</h2>
            <button type="button" className="iconbtn" aria-label="Close" onClick={() => dialog.current?.close()}>
              <Ico n="x" />
            </button>
          </div>
          <div className="modal-b">
            <p style={{ fontSize: 14 }}>Its code, runs and change requests go with it.</p>
            <div className="field">
              <label htmlFor="del-n">
                Type <code>{repo}</code> to confirm
              </label>
              <input id="del-n" className="inp mono" value={typed} onChange={(e) => setTyped(e.target.value)} autoComplete="off" autoCapitalize="none" spellCheck={false} />
            </div>
            {err ? (
              <p className="err-t" role="alert">
                {err}
              </p>
            ) : null}
          </div>
          <div className="modal-f">
            <button type="button" className="btn ghost sm" onClick={() => dialog.current?.close()}>
              Cancel
            </button>
            <button className="btn danger sm" disabled={busy || typed !== repo}>
              {busy ? "Deleting…" : "Delete repository"}
            </button>
          </div>
        </form>
      </dialog>
    </>
  );
}
