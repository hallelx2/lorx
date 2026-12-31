"use client";
// Repository secrets (/api/v1/repos/{owner}/{repo}/secrets). A value is sealed when it is saved
// and never comes back, so a row can only be replaced or removed. Both ask for the password.
import { useRouter } from "next/navigation";
import { useRef, useState } from "react";
import type { components } from "@lorx/api";
import { useConfirm } from "@/module/app/components/account/Confirm";
import { Ico } from "@/module/app/components/Ico";
import { agoPhrase, exact } from "@/module/app/format";
import { api, LorxApiError, messageOf, send } from "@/module/cr/client/mutate";
import { toast } from "@/module/site/behaviors/site";

type Secret = components["schemas"]["SecretOut"];

export function SecretsPanel({ owner, repo, secrets, now }: { owner: string; repo: string; secrets: Secret[]; now: number }) {
  const router = useRouter();
  const [confirmNode, confirm] = useConfirm();
  const dialog = useRef<HTMLDialogElement>(null);
  const [editing, setEditing] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [value, setValue] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  const open = (existing: string | null) => {
    setEditing(existing);
    setName(existing ?? "");
    setValue("");
    setErr(null);
    dialog.current?.showModal();
  };
  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setErr(null);
    try {
      const made = await send((headers) =>
        api().PUT("/api/v1/repos/{owner}/{repo}/secrets/{name}", { params: { path: { owner, repo, name: name.trim() } }, headers, body: { value } }),
      );
      dialog.current?.close();
      toast(made.warning ?? (made.replaced ? `Updated ${made.secret.name}.` : `Added ${made.secret.name}.`));
      router.refresh();
    } catch (x) {
      if (!(x instanceof LorxApiError && x.code === "step_up_cancelled")) setErr(messageOf(x));
    } finally {
      setBusy(false);
    }
  };
  const remove = async (s: Secret) => {
    if (!(await confirm({ title: `Remove ${s.name}?`, body: "Jobs that use it will run without it from now on. The value can't be brought back.", yes: "Remove secret" }))) return;
    try {
      await send((headers) => api().DELETE("/api/v1/repos/{owner}/{repo}/secrets/{name}", { params: { path: { owner, repo, name: s.name } }, headers }));
      toast(`Removed ${s.name}.`);
      router.refresh();
    } catch (x) {
      if (!(x instanceof LorxApiError && x.code === "step_up_cancelled")) toast(messageOf(x));
    }
  };

  return (
    <section className="panel raised" data-od-id="secrets">
      <div className="panel-h">
        <Ico n="key" />
        <h2>Secrets</h2>
        <div className="r">
          <button type="button" className="btn sm" onClick={() => open(null)} data-add-secret="">
            <Ico n="plus" />
            Add secret
          </button>
        </div>
      </div>
      {secrets.map((s) => (
        <div className="srow" key={s.name} data-secret-name={s.name}>
          <Ico n="lock" />
          <div>
            <p className="st1 mono" style={{ fontSize: 13 }}>
              {s.name}
            </p>
            <p className="st2" title={exact(s.updated_at)}>
              updated {agoPhrase(s.updated_at, now)}
              {s.updated_by ? ` by ${s.updated_by}` : ""}
            </p>
          </div>
          <span className="mono faint hide-m" style={{ letterSpacing: ".2em" }} aria-hidden="true">
            ••••••••
          </span>
          <button type="button" className="btn ghost sm" onClick={() => open(s.name)} aria-label={`Update ${s.name}`}>
            Update
          </button>
          <button type="button" className="iconbtn" onClick={() => void remove(s)} aria-label={`Remove ${s.name}`}>
            <Ico n="trash" />
          </button>
        </div>
      ))}
      {secrets.length ? null : (
        <div className="none" data-no-secrets="">
          <b>No secrets yet</b>
          Add a token or a password a job needs. It arrives as an environment variable, and its value is hidden in logs.
        </div>
      )}
      <dialog className="modal" ref={dialog} aria-labelledby="sec-t" onClose={() => setValue("")}>
        <form onSubmit={save}>
          <div className="modal-h">
            <h2 id="sec-t">{editing ? `Update ${editing}` : "Add a secret"}</h2>
            <button type="button" className="iconbtn" aria-label="Close" onClick={() => dialog.current?.close()}>
              <Ico n="x" />
            </button>
          </div>
          <div className="modal-b">
            {editing ? null : (
              <div className="field">
                <label htmlFor="sec-n">Name</label>
                <input id="sec-n" className="inp mono" value={name} onChange={(e) => setName(e.target.value.toUpperCase())} placeholder="CARGO_REGISTRY_TOKEN" autoComplete="off" spellCheck={false} required />
              </div>
            )}
            <div className="field">
              <label htmlFor="sec-v">Value</label>
              <textarea id="sec-v" className="ta mono" rows={3} value={value} onChange={(e) => setValue(e.target.value)} autoComplete="off" spellCheck={false} required />
              <span className="hint">Sealed when you save it. Nobody can read it back, you included.</span>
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
            <button className="btn pri sm" disabled={busy || !name.trim() || !value}>
              {busy ? "Saving…" : "Save secret"}
            </button>
          </div>
        </form>
      </dialog>
      {confirmNode}
    </section>
  );
}
