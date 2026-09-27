"use client";
// Branch rules, edited in place (HAL-1646). Every change goes through `send`, which asks for the
// password when the server wants a fresh confirmation, and the page is refreshed from the server
// after each save, so what shows is what the server holds.
import { useRouter } from "next/navigation";
import { useState } from "react";
import type { components } from "@lorx/api";
import { Icon } from "@/module/app/components/Icon";
import { api, messageOf, send } from "@/module/cr/client/mutate";

type Rule = components["schemas"]["BranchRuleOut"];
type Settings = { require_change_request: boolean; block_force_push: boolean; block_deletion: boolean };

const SETTINGS: [keyof Settings, string, string][] = [
  ["require_change_request", "Require a change request", "Nobody pushes to it directly: changes land by merging a change request."],
  ["block_force_push", "Block force pushes", "Its history can only move forward."],
  ["block_deletion", "Block deletion", "It can't be deleted."],
];

/** The server also refuses deleting a branch that needs a change request or can't be force-pushed:
 * otherwise it could be deleted and pushed again with any history. */
const deletionImplied = (s: Settings) => s.require_change_request || s.block_force_push;

function summary(s: Settings): string {
  const on = [s.require_change_request && "change request required", s.block_force_push && "no force pushes", (s.block_deletion || deletionImplied(s)) && "can't be deleted"].filter(Boolean);
  return on.length ? on.join(" · ").replace(/^./, (c) => c.toUpperCase()) : "No protections turned on";
}

function Switch({ on, label, disabled, onChange }: { on: boolean; label: string; disabled?: boolean; onChange: (v: boolean) => void }) {
  return <button type="button" className="switch" role="switch" aria-checked={on} aria-label={label} disabled={disabled} onClick={() => onChange(!on)} />;
}

/** The three settings as switches; deletion shows as blocked, and can't be turned off, while the others imply it. */
function Rows({ s, set, disabled }: { s: Settings; set: (s: Settings) => void; disabled: boolean }) {
  return (
    <>
      {SETTINGS.map(([k, title, d]) => {
        const implied = k === "block_deletion" && deletionImplied(s);
        return (
          <div className="set-row" key={k}>
            <div>
              <b>{title}</b>
              <span className="d">{implied ? "Always, while a change request is required or force pushes are blocked." : d}</span>
            </div>
            <Switch on={s[k] || implied} label={title} disabled={disabled || implied} onChange={(v) => set({ ...s, [k]: v })} />
          </div>
        );
      })}
    </>
  );
}

function Card({ rule, admin, owner, repo, isDefault }: { rule: Rule; admin: boolean; owner: string; repo: string; isDefault: boolean }) {
  const router = useRouter();
  const [open, setOpen] = useState(false);
  const [s, setS] = useState<Settings>({ require_change_request: rule.require_change_request, block_force_push: rule.block_force_push, block_deletion: rule.block_deletion });
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const dirty = SETTINGS.some(([k]) => s[k] !== rule[k]);
  const params = { path: { owner, repo, id: rule.id } };
  const run = async (what: () => Promise<unknown>) => {
    setBusy(true);
    setErr(null);
    try {
      await what();
      router.refresh();
    } catch (e) {
      setErr(messageOf(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <section className={`rule${open ? " open" : ""}`} data-rule={rule.pattern}>
      <button className="rh" aria-expanded={open} onClick={() => setOpen((o) => !o)}>
        <Icon id="d-shield" />
        <span>
          <b>{rule.pattern}</b>
          <small>{summary(rule)}</small>
        </span>
        {isDefault ? <span className="lb solid">Default branch</span> : <span></span>}
        <Icon id="d-chev-d" className="cv" />
      </button>
      <div className="rb">
        <Rows s={s} set={setS} disabled={!admin || busy} />
        {admin ? (
          <div className="box-f">
            {err ? (
              <span role="alert" style={{ color: "var(--danger, #c0392b)" }} data-rule-error="">
                {err}
              </span>
            ) : confirmDelete ? (
              <span data-confirm-delete="">{`Remove every protection from ${rule.pattern}?`}</span>
            ) : (
              <span>Rules apply to the next push straight away.</span>
            )}
            {confirmDelete ? (
              <>
                <button className="btn btn-ghost btn-xs" style={{ marginLeft: "auto" }} disabled={busy} onClick={() => setConfirmDelete(false)}>
                  Keep it
                </button>
                <button
                  className="btn btn-dark btn-xs"
                  disabled={busy}
                  data-del-rule-confirm=""
                  onClick={() => run(() => send((headers) => api().DELETE("/api/v1/repos/{owner}/{repo}/rules/{id}", { params, headers })))}
                >
                  {busy ? "Removing…" : "Remove rule"}
                </button>
              </>
            ) : (
              <button className="btn btn-ghost btn-xs" style={{ marginLeft: "auto" }} disabled={busy} data-del-rule="" onClick={() => setConfirmDelete(true)}>
                Delete rule
              </button>
            )}
            <button
              className="btn btn-dark btn-xs"
              disabled={busy || !dirty}
              hidden={confirmDelete}
              data-save-rule=""
              onClick={() => run(() => send((headers) => api().PATCH("/api/v1/repos/{owner}/{repo}/rules/{id}", { params, headers, body: s })))}
            >
              {busy ? "Saving…" : "Save"}
            </button>
          </div>
        ) : null}
      </div>
    </section>
  );
}

function AddRule({ owner, repo, defaultBranch, taken, onDone }: { owner: string; repo: string; defaultBranch: string; taken: boolean; onDone: () => void }) {
  const router = useRouter();
  const [pattern, setPattern] = useState(taken ? "" : defaultBranch);
  const [s, setS] = useState<Settings>({ require_change_request: true, block_force_push: true, block_deletion: true });
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const add = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setErr(null);
    try {
      await send((headers) => api().POST("/api/v1/repos/{owner}/{repo}/rules", { params: { path: { owner, repo } }, headers, body: { pattern: pattern.trim(), ...s } }));
      onDone();
      router.refresh();
    } catch (e) {
      setErr(messageOf(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form className="rule open" onSubmit={add} data-add-rule-form="">
      <div className="set-row">
        <div>
          <b>Branch</b>
          <span className="d">A branch name, or a pattern such as release/* for every branch it matches.</span>
        </div>
        <input className="inp mono" style={{ width: "220px" }} value={pattern} onChange={(e) => setPattern(e.target.value)} aria-label="Branch or pattern" autoFocus required />
      </div>
      <div className="rb" style={{ display: "block" }}>
        <Rows s={s} set={setS} disabled={busy} />
        <div className="box-f">
          {err ? (
            <span role="alert" style={{ color: "var(--danger, #c0392b)" }} data-rule-error="">
              {err}
            </span>
          ) : null}
          <button type="button" className="btn btn-ghost btn-xs" style={{ marginLeft: "auto" }} onClick={onDone} disabled={busy}>
            Cancel
          </button>
          <button type="submit" className="btn btn-dark btn-xs" disabled={busy || !pattern.trim()} data-create-rule="">
            {busy ? "Adding…" : "Add rule"}
          </button>
        </div>
      </div>
    </form>
  );
}

export function RulesEditor({ owner, repo, defaultBranch, rules, admin }: { owner: string; repo: string; defaultBranch: string; rules: Rule[]; admin: boolean }) {
  const [adding, setAdding] = useState(false);
  const taken = rules.some((r) => r.pattern === defaultBranch);
  return (
    <>
      <div className="sec-h">
        <div>
          <h2>Branch rules</h2>
          <p>What has to be true before anything lands on a branch.</p>
        </div>
        {admin && !adding ? (
          <div className="acts">
            <button className="btn btn-dark btn-s" data-add-rule="" onClick={() => setAdding(true)}>
              <Icon id="d-plus" />
              Add rule
            </button>
          </div>
        ) : null}
      </div>
      {adding ? <AddRule owner={owner} repo={repo} defaultBranch={defaultBranch} taken={taken} onDone={() => setAdding(false)} /> : null}
      {rules.length ? (
        <div data-rules="" style={{ marginTop: adding ? "14px" : 0 }}>
          {rules.map((r) => (
            // Keyed on the saved version too: a rule changed elsewhere starts its card afresh
            // after a refresh, rather than keeping switches that would save the old values back.
            <Card key={`${r.id}@${r.updated_at}`} rule={r} admin={admin} owner={owner} repo={repo} isDefault={r.pattern === defaultBranch} />
          ))}
        </div>
      ) : !adding ? (
        <section className="box" data-no-rules="">
          <p style={{ padding: "22px 20px", fontSize: "14px", color: "var(--muted)", lineHeight: 1.6 }}>
            {`No branch rules yet: anyone who can push can change ${defaultBranch} directly, force-push it or delete it.`}
            {admin ? ` Add a rule to protect ${defaultBranch}.` : ""}
          </p>
        </section>
      ) : null}
    </>
  );
}
