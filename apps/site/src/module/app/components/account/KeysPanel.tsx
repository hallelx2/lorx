"use client";

// Settings → Account → SSH and signing keys, on /api/v1/user/keys. Adding a key, or letting an
// existing key push, needs step-up. A pasted private key is caught here and never sent; the
// server refuses one too (422 `private_key`) and stores nothing. Its other refusals (a key
// already on this account or another, a malformed key, a bad name) show under the field they
// are about.

import { useEffect, useRef, useState } from "react";
import { useRouter } from "next/navigation";
import type { components } from "@lorx/api";
import { api, LorxApiError, unwrap } from "@/lib/api";
import { toast } from "@/module/site/behaviors/site";
import { day, exact, relative, USAGE_LABEL, useNow } from "./format";
import { StepUpCancelled, useStepUp } from "./StepUp";
import { useConfirm } from "./Confirm";

type Key = components["schemas"]["KeyOut"];
type Usage = components["schemas"]["KeyUsage"];
type Loaded<T> = { ok: true; data: T } | { ok: false; message: string; requestId: string };

const USAGES: Usage[] = ["both", "auth", "signing"];
const PRIVATE = /PRIVATE KEY/;
const PRIVATE_MSG = "That is a private key. Don’t paste it anywhere; use the .pub file next to it.";

const errMsg = (e: unknown) => (e instanceof LorxApiError ? e.message : "Couldn't reach Lorx. Try again.");

function UsagePicker({ value, onChange, label }: { value: Usage; onChange: (u: Usage) => void; label: string }) {
  return (
    <div className="seg2" role="tablist" aria-label={label} data-k-kind="">
      {USAGES.map((u) => (
        <button type="button" role="tab" key={u} aria-selected={value === u} data-v={u} onClick={() => onChange(u)}>
          {USAGE_LABEL[u]}
        </button>
      ))}
    </div>
  );
}

export function KeysPanel({ keys, now: serverNow }: { keys: Loaded<Key[]>; now: number }) {
  const router = useRouter();
  const { run } = useStepUp();
  const [confirmNode, confirm] = useConfirm();
  const [items, setItems] = useState<Key[]>(keys.ok ? keys.data : []);
  useEffect(() => setItems(keys.ok ? keys.data : []), [keys]);
  const [busy, setBusy] = useState<string | null>(null);
  const now = useNow(serverNow);

  // add
  const addDialog = useRef<HTMLDialogElement>(null);
  const addName = useRef<HTMLInputElement>(null);
  const [name, setName] = useState("");
  const [usage, setUsage] = useState<Usage>("both");
  const [value, setValue] = useState("");
  const [fields, setFields] = useState<Record<string, string>>({});
  const [adding, setAdding] = useState(false);

  // edit
  const editDialog = useRef<HTMLDialogElement>(null);
  const [editing, setEditing] = useState<Key | null>(null);
  const [editName, setEditName] = useState("");
  const [editUsage, setEditUsage] = useState<Usage>("both");
  const [editFields, setEditFields] = useState<Record<string, string>>({});
  const [saving, setSaving] = useState(false);

  const openAdd = () => {
    setName("");
    setUsage("both");
    setValue("");
    setFields({});
    addDialog.current?.showModal();
    requestAnimationFrame(() => addName.current?.focus());
  };

  const add = async (e: React.FormEvent) => {
    e.preventDefault();
    const key = value.trim();
    if (!key) return setFields({ key: "Paste the public key: the contents of a .pub file, such as ~/.ssh/id_ed25519.pub." });
    // Never send a private key anywhere, not even to be refused.
    if (PRIVATE.test(key)) return setFields({ key: PRIVATE_MSG });
    setFields({});
    setAdding(true);
    try {
      const made = await run(async (headers) => unwrap(await api().POST("/api/v1/user/keys", { body: { name: name.trim(), key, usage }, headers })));
      setItems((xs) => [made, ...xs]);
      addDialog.current?.close();
      toast(`Added ${made.name}. ${made.usage === "signing" ? "Commits it signs now show as verified." : "It can push over SSH now."}`);
      router.refresh();
    } catch (err) {
      if (err instanceof StepUpCancelled) return;
      if (err instanceof LorxApiError && Object.keys(err.fields).length) setFields(err.fields);
      else if (err instanceof LorxApiError && ["key_exists", "key_in_use", "private_key"].includes(err.code)) setFields({ key: err.message });
      else toast(errMsg(err));
    } finally {
      setAdding(false);
    }
  };

  const openEdit = (k: Key) => {
    setEditing(k);
    setEditName(k.name);
    setEditUsage(k.usage);
    setEditFields({});
    editDialog.current?.showModal();
  };

  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!editing) return;
    const body: { name?: string; usage?: Usage } = {};
    if (editName.trim() !== editing.name) body.name = editName.trim();
    if (editUsage !== editing.usage) body.usage = editUsage;
    if (!Object.keys(body).length) return editDialog.current?.close();
    setSaving(true);
    try {
      const updated = await run(async (headers) =>
        unwrap(await api().PATCH("/api/v1/user/keys/{id}", { params: { path: { id: editing.id } }, body, headers })),
      );
      setItems((xs) => xs.map((x) => (x.id === updated.id ? updated : x)));
      editDialog.current?.close();
      toast(`Saved ${updated.name}: ${USAGE_LABEL[updated.usage].toLowerCase()}.`);
      router.refresh();
    } catch (err) {
      if (err instanceof StepUpCancelled) return;
      if (err instanceof LorxApiError && Object.keys(err.fields).length) setEditFields(err.fields);
      else toast(errMsg(err));
    } finally {
      setSaving(false);
    }
  };

  const remove = async (k: Key) => {
    const yes = await confirm({
      title: `Remove ${k.name}?`,
      body: "It stops working for git over SSH at once, and commits it signed show as unverified from then on.",
      yes: "Remove key",
    });
    if (!yes) return;
    setBusy(k.id);
    try {
      unwrap(await api().DELETE("/api/v1/user/keys/{id}", { params: { path: { id: k.id } } }));
      setItems((xs) => xs.filter((x) => x.id !== k.id));
      toast(`Removed ${k.name}. It can no longer push or sign.`);
      router.refresh();
    } catch (err) {
      toast(errMsg(err));
    } finally {
      setBusy(null);
    }
  };

  const nameBox = (id: string, v: string, set: (s: string) => void, err?: string, ref?: React.Ref<HTMLInputElement>, placeholder = "Work laptop") => (
    <div className="field">
      <label htmlFor={id}>Name</label>
      <input id={id} ref={ref} className="inp" placeholder={placeholder} data-k-name="" value={v} maxLength={100} onChange={(e) => set(e.target.value)} aria-invalid={err ? true : undefined} />
      {err ? <span className="err-t">{err}</span> : null}
    </div>
  );

  return (
    <>
      <div className="ph">
        <div>
          <h1>SSH and signing keys</h1>
          <p>Push over SSH, and sign commits so they show as verified.</p>
        </div>
        <div className="acts">
          <button className="btn btn-dark btn-s" data-add-key="" onClick={openAdd} disabled={!keys.ok}>
            <svg aria-hidden="true">
              <use href="#d-plus" />
            </svg>
            Add key
          </button>
        </div>
      </div>
      <section className="box">
        <div className="box-h">
          Keys<span className="count">{keys.ok ? items.length : ""}</span>
        </div>
        <div className="rows" data-keys="">
          {!keys.ok ? (
            <div className="empty">
              <b>Couldn&rsquo;t load your keys</b>
              {keys.message}
              {keys.requestId ? ` (${keys.requestId})` : ""}
            </div>
          ) : items.length === 0 ? (
            <div className="empty">
              <b>No keys yet</b>Add one to push over SSH or sign commits.
            </div>
          ) : (
            items.map((k) => (
              <div className="krow" key={k.id} data-key={k.name}>
                <svg aria-hidden="true">
                  <use href="#d-key" />
                </svg>
                <div>
                  <b>{k.name}</b>
                  <code title={k.public_key}>{k.fingerprint}</code>
                  <small>
                    {USAGE_LABEL[k.usage]} · {k.algorithm} ·{" "}
                    {k.last_used_at ? <span title={exact(k.last_used_at)}>{`used ${relative(k.last_used_at, now)}`}</span> : "never used"} · added {day(k.created_at)}
                  </small>
                </div>
                <div style={{ display: "flex", gap: 6 }}>
                  <button className="btn btn-ghost btn-xs" data-edit-key="" disabled={busy === k.id} onClick={() => openEdit(k)}>
                    Edit
                  </button>
                  <button className="btn btn-ghost btn-xs" data-rm-key="" disabled={busy === k.id} onClick={() => void remove(k)}>
                    Remove
                  </button>
                </div>
              </div>
            ))
          )}
        </div>
      </section>
      <p className="muted" style={{ fontSize: 13, marginTop: 12 }}>
        Signing with your SSH key: <code style={{ fontSize: 12 }}>git config --global gpg.format ssh</code>. bit sets this up for you on <code style={{ fontSize: 12 }}>bit auth login</code>.
      </p>

      <dialog className="modal" id="key" ref={addDialog} aria-labelledby="k-t">
        <form data-kf="" noValidate onSubmit={add}>
          <div className="modal-h">
            <h2 id="k-t">Add a key</h2>
            <button type="button" className="icon-btn sm" aria-label="Close" onClick={() => addDialog.current?.close()}>
              <svg aria-hidden="true">
                <use href="#d-x" />
              </svg>
            </button>
          </div>
          <div className="modal-b">
            {nameBox("k-n", name, setName, fields.name, addName)}
            <div className="field">
              <span className="lbl">Use it for</span>
              <UsagePicker value={usage} onChange={setUsage} label="Use it for" />
            </div>
            <div className="field">
              <label htmlFor="k-v">Public key</label>
              <textarea
                id="k-v"
                className="ta mono"
                rows={4}
                style={{ minHeight: 96 }}
                placeholder="ssh-ed25519 AAAA… you@laptop"
                data-k-val=""
                value={value}
                spellCheck={false}
                autoComplete="off"
                onChange={(e) => setValue(e.target.value)}
                aria-invalid={fields.key ? true : undefined}
                aria-describedby={fields.key ? "k-err" : undefined}
              />
              {fields.key ? (
                <span className="err-t" id="k-err" data-k-err="">
                  {fields.key}
                </span>
              ) : (
                <span className="hint">One line from a .pub file. With no name, the key&rsquo;s own comment is used.</span>
              )}
            </div>
          </div>
          <div className="modal-f">
            <button type="button" className="btn btn-ghost btn-s" onClick={() => addDialog.current?.close()}>
              Cancel
            </button>
            <button className="btn btn-dark btn-s" disabled={adding}>
              {adding ? "Adding…" : "Add key"}
            </button>
          </div>
        </form>
      </dialog>

      <dialog className="modal" id="key-edit" ref={editDialog} aria-labelledby="ke-t">
        <form noValidate onSubmit={save}>
          <div className="modal-h">
            <h2 id="ke-t">Edit {editing?.name ?? "key"}</h2>
            <button type="button" className="icon-btn sm" aria-label="Close" onClick={() => editDialog.current?.close()}>
              <svg aria-hidden="true">
                <use href="#d-x" />
              </svg>
            </button>
          </div>
          <div className="modal-b">
            {nameBox("ke-n", editName, setEditName, editFields.name)}
            <div className="field">
              <span className="lbl">Use it for</span>
              <UsagePicker value={editUsage} onChange={setEditUsage} label="Use it for" />
              {editing && editUsage !== "signing" && editing.usage === "signing" ? (
                <span className="hint">Letting a key push asks you to confirm it&rsquo;s you.</span>
              ) : null}
            </div>
            {editing ? (
              <p className="muted" style={{ fontSize: 13 }}>
                <code style={{ fontSize: 12 }}>{editing.fingerprint}</code>
              </p>
            ) : null}
          </div>
          <div className="modal-f">
            <button type="button" className="btn btn-ghost btn-s" onClick={() => editDialog.current?.close()}>
              Cancel
            </button>
            <button className="btn btn-dark btn-s" disabled={saving}>
              {saving ? "Saving…" : "Save"}
            </button>
          </div>
        </form>
      </dialog>
      {confirmNode}
    </>
  );
}
