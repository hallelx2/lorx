"use client";

// Settings → Account → Access tokens, on /api/v1/user/tokens. Creating and renewing need
// step-up. The secret is in the create answer only: it is shown once in the dialog, with a copy
// button, and dropped from memory when the dialog closes. After that the list shows only the
// token's `display` (its prefix and last four characters).

import { useEffect, useRef, useState } from "react";
import { useRouter } from "next/navigation";
import type { components } from "@lorx/api";
import { api, LorxApiError, unwrap } from "@/lib/api";
import { toast } from "@/module/site/behaviors/site";
import { AREAS, day, exact, relative, type Area, type Level, useNow } from "./format";
import { StepUpCancelled, useStepUp } from "./StepUp";
import { useConfirm } from "./Confirm";

type Token = components["schemas"]["TokenOut"];
type ScopeRepo = { fullName: string; visibility: string };
type Loaded<T> = { ok: true; data: T } | { ok: false; message: string; requestId: string };

const EXPIRY = [
  [7, "in 7 days"],
  [30, "in 30 days"],
  [90, "in 90 days"],
  [365, "in 1 year"],
] as const;

/** The design's defaults for a new token. */
const DEFAULT_PERMS: Record<Area, Level> = { code: "read", change_requests: "read", issues: "none", runs: "write", releases: "write" };

function scopeLabel(t: Token): string {
  if (t.repo_scope.kind === "all_mine") return "All my repositories";
  if (t.repo_scope.kind === "repo") return t.repo_scope.repo ?? "A repository that has since been deleted";
  return "An organisation's repositories";
}

function statusText(t: Token, now: number): string {
  if (t.status === "revoked") return t.revoked_at ? `revoked ${relative(t.revoked_at, now)}` : "revoked";
  if (t.status === "expired") return `expired ${relative(t.expires_at, now)}`;
  return `expires ${relative(t.expires_at, now)}`;
}

const scopes = (t: Token) => [
  ...AREAS.filter(([k]) => (t.permissions[k] ?? "none") !== "none").map(([k, label]) => `${label.toLowerCase()}: ${t.permissions[k]}`),
  ...(t.permissions.create_repos ? ["create repositories"] : []),
];

const errMsg = (e: unknown) => (e instanceof LorxApiError ? e.message : "Couldn't reach Lorx. Try again.");

export function TokensPanel({ tokens, scopeRepos, gitHttps, now: serverNow }: { tokens: Loaded<Token[]>; scopeRepos: Loaded<ScopeRepo[]>; gitHttps: string; now: number }) {
  const router = useRouter();
  const { run } = useStepUp();
  const [confirmNode, confirm] = useConfirm();
  const [items, setItems] = useState<Token[]>(tokens.ok ? tokens.data : []);
  useEffect(() => setItems(tokens.ok ? tokens.data : []), [tokens]);
  const [busy, setBusy] = useState<string | null>(null);

  // the create dialog
  const dialog = useRef<HTMLDialogElement>(null);
  const nameRef = useRef<HTMLInputElement>(null);
  const repos = scopeRepos.ok ? scopeRepos.data : [];
  const defaultScope = repos[0] ? `repo:${repos[0].fullName}` : "all_mine";
  const [name, setName] = useState("");
  const [days, setDays] = useState(30);
  const [scope, setScope] = useState(defaultScope);
  const [perms, setPerms] = useState<Record<Area, Level>>(DEFAULT_PERMS);
  // Creating repositories is its own permission, and only a token for all your repositories can
  // hold it (the server refuses it on a single-repository token).
  const [createRepos, setCreateRepos] = useState(false);
  const canCreateRepos = scope === "all_mine";
  const [fields, setFields] = useState<Record<string, string>>({});
  const [creating, setCreating] = useState(false);
  const [secret, setSecret] = useState<string | null>(null);

  const now = useNow(serverNow);

  const open = () => {
    setName("");
    setDays(30);
    setScope(defaultScope);
    setPerms(DEFAULT_PERMS);
    setCreateRepos(false);
    setFields({});
    setSecret(null);
    setCreating(false);
    dialog.current?.showModal();
    requestAnimationFrame(() => nameRef.current?.focus());
  };

  const create = async (e: React.FormEvent) => {
    e.preventDefault();
    if (secret) return dialog.current?.close();
    const n = name.trim();
    const local: Record<string, string> = {};
    if (!n) local.name = "Give it a name you'll recognise.";
    if (AREAS.every(([k]) => perms[k] === "none") && !(createRepos && canCreateRepos)) local.permissions = "Give the token at least one permission.";
    setFields(local);
    if (Object.keys(local).length) {
      if (local.name) nameRef.current?.focus();
      return;
    }
    setCreating(true);
    try {
      const repo_scope = scope === "all_mine" ? ("all_mine" as const) : { repo: scope.slice("repo:".length) };
      const made = await run(async (headers) =>
        unwrap(await api().POST("/api/v1/user/tokens", { body: { name: n, expires_in_days: days, repo_scope, permissions: { ...perms, create_repos: createRepos && canCreateRepos } }, headers })),
      );
      setItems((xs) => [made.token, ...xs]);
      setSecret(made.secret);
      router.refresh();
    } catch (err) {
      if (err instanceof StepUpCancelled) return;
      if (err instanceof LorxApiError && Object.keys(err.fields).length) setFields(err.fields);
      else toast(errMsg(err));
    } finally {
      setCreating(false);
    }
  };

  const renew = async (t: Token) => {
    setBusy(t.id);
    try {
      const renewed = await run(async (headers) =>
        unwrap(await api().POST("/api/v1/user/tokens/{id}/renew", { params: { path: { id: t.id } }, headers })),
      );
      setItems((xs) => xs.map((x) => (x.id === t.id ? renewed : x)));
      toast(`Renewed ${t.name} until ${day(renewed.expires_at)}. Same token, same permissions.`);
      router.refresh();
    } catch (err) {
      if (!(err instanceof StepUpCancelled)) toast(errMsg(err));
    } finally {
      setBusy(null);
    }
  };

  const revoke = async (t: Token) => {
    const live = t.status === "active";
    const yes = await confirm(
      live
        ? { title: `Revoke ${t.name}?`, body: "It stops working at once, for the API and for git over HTTPS. Anything using it will need a new token.", yes: "Revoke token" }
        : { title: `Delete ${t.name}?`, body: "It no longer works; this removes it from the list.", yes: "Delete token" },
    );
    if (!yes) return;
    setBusy(t.id);
    try {
      unwrap(await api().DELETE("/api/v1/user/tokens/{id}", { params: { path: { id: t.id } } }));
      setItems((xs) =>
        live ? xs.map((x) => (x.id === t.id ? { ...x, status: "revoked", revoked_at: new Date().toISOString() } : x)) : xs.filter((x) => x.id !== t.id),
      );
      toast(live ? `Revoked ${t.name}. It no longer works.` : `Deleted ${t.name}.`);
      router.refresh();
    } catch (err) {
      toast(errMsg(err));
    } finally {
      setBusy(null);
    }
  };

  const copySecret = async () => {
    if (!secret) return;
    try {
      await navigator.clipboard.writeText(secret);
      toast("Token copied.");
    } catch {
      toast("Couldn't copy. Select the token and copy it by hand.");
    }
  };

  return (
    <>
      <div className="ph">
        <div>
          <h1>Access tokens</h1>
          <p>For scripts and tools that talk to the Lorx API or push over HTTPS. For agents, use agent tokens in a repository&rsquo;s Access settings.</p>
        </div>
        <div className="acts">
          <button className="btn btn-dark btn-s" data-add-token="" onClick={open} disabled={!tokens.ok}>
            <svg aria-hidden="true">
              <use href="#d-plus" />
            </svg>
            New token
          </button>
        </div>
      </div>
      <section className="box">
        <div className="rows" data-tokens="">
          {!tokens.ok ? (
            <div className="empty">
              <b>Couldn&rsquo;t load your tokens</b>
              {tokens.message}
              {tokens.requestId ? ` (${tokens.requestId})` : ""}
            </div>
          ) : items.length === 0 ? (
            <div className="empty">
              <b>No tokens</b>Create one for a script or tool.
            </div>
          ) : (
            items.map((t) => {
              const dead = t.status !== "active";
              const atLimit = new Date(t.expires_at).getTime() >= new Date(t.max_expires_at).getTime();
              return (
                <div className="krow" key={t.id} data-token={t.name}>
                  <svg aria-hidden="true">
                    <use href="#d-lock" />
                  </svg>
                  <div>
                    <b>{t.name}</b>
                    <code>{t.display}</code>
                    <small>
                      {scopeLabel(t)} ·{" "}
                      <span className={dead ? "bad-t" : ""} title={exact(t.status === "revoked" && t.revoked_at ? t.revoked_at : t.expires_at)}>
                        {statusText(t, now)}
                      </span>{" "}
                      ·{" "}
                      {t.last_used_at ? (
                        <span title={`${exact(t.last_used_at)}${t.last_used_ip ? ` from ${t.last_used_ip}` : ""}`}>{`${dead ? "last used" : "used"} ${relative(t.last_used_at, now)}`}</span>
                      ) : (
                        "never used"
                      )}
                    </small>
                    <div className="scopes">
                      {scopes(t).map((s) => (
                        <code key={s}>{s}</code>
                      ))}
                    </div>
                  </div>
                  <div style={{ display: "flex", gap: 6 }}>
                    {!dead ? (
                      <button
                        className="btn btn-ghost btn-xs"
                        data-renew=""
                        disabled={busy === t.id || atLimit}
                        title={atLimit ? "This token has reached its one-year limit. Create a new one." : "Add 30 days. Same token, same permissions."}
                        onClick={() => void renew(t)}
                      >
                        Renew
                      </button>
                    ) : null}
                    <button className="btn btn-ghost btn-xs" data-revoke="" disabled={busy === t.id} onClick={() => void revoke(t)}>
                      {dead ? "Delete" : "Revoke"}
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>
      </section>

      <dialog className="modal" id="tok" ref={dialog} aria-labelledby="tk-t" style={{ width: "min(600px,calc(100% - 32px))" }} onClose={() => setSecret(null)}>
        <form data-tf="" noValidate onSubmit={create}>
          <div className="modal-h">
            <h2 id="tk-t">{secret ? "Your new token" : "New access token"}</h2>
            <button type="button" className="icon-btn sm" aria-label="Close" onClick={() => dialog.current?.close()}>
              <svg aria-hidden="true">
                <use href="#d-x" />
              </svg>
            </button>
          </div>
          {secret ? (
            <div className="modal-b" data-tf-body="">
              <p style={{ fontSize: 14 }}>Copy it now. You won&rsquo;t see it again.</p>
              <div className="tok-once">
                <code data-secret="">{secret}</code>
                <button type="button" className="btn btn-ghost btn-xs" style={{ justifySelf: "start" }} onClick={() => void copySecret()}>
                  <svg aria-hidden="true">
                    <use href="#d-copy" />
                  </svg>
                  Copy token
                </button>
              </div>
              <p className="muted" style={{ fontSize: 13 }}>
                For git over HTTPS, use it as the password with your username
                {gitHttps ? (
                  <>
                    {" "}
                    at <code style={{ fontSize: 12 }}>{gitHttps}</code>
                  </>
                ) : null}
                . For the API, send <code style={{ fontSize: 12 }}>Authorization: Bearer &lt;token&gt;</code>.
              </p>
            </div>
          ) : (
            <div className="modal-b" data-tf-body="">
              <div className="two">
                <div className="field">
                  <label htmlFor="tk-n">Name</label>
                  <input
                    id="tk-n"
                    ref={nameRef}
                    className="inp"
                    placeholder="release script"
                    data-t-name=""
                    value={name}
                    maxLength={100}
                    onChange={(e) => setName(e.target.value)}
                    aria-invalid={fields.name ? true : undefined}
                  />
                  {fields.name ? <span className="err-t">{fields.name}</span> : null}
                </div>
                <div className="field">
                  <label htmlFor="tk-e">Expires</label>
                  <select id="tk-e" className="sel" data-t-exp="" value={days} onChange={(e) => setDays(Number(e.target.value))}>
                    {EXPIRY.map(([d, label]) => (
                      <option key={d} value={d}>
                        {label}
                      </option>
                    ))}
                  </select>
                  {fields.expires_in_days ? <span className="err-t">{fields.expires_in_days}</span> : <span className="hint">Renew it for 30 more days at a time, up to a year.</span>}
                </div>
              </div>
              <div className="field">
                <label htmlFor="tk-r">Repositories</label>
                <select id="tk-r" className="sel" data-t-repo="" value={scope} onChange={(e) => setScope(e.target.value)} aria-invalid={fields.repo_scope ? true : undefined}>
                  {repos.map((r) => (
                    <option key={r.fullName} value={`repo:${r.fullName}`}>
                      {r.fullName}
                    </option>
                  ))}
                  <option value="all_mine">All my repositories</option>
                </select>
                {fields.repo_scope ? (
                  <span className="err-t">{fields.repo_scope}</span>
                ) : (
                  <span className="hint">
                    {scopeRepos.ok
                      ? "One of your repositories, or all of them. Scoping a token to an organisation is not available yet."
                      : `Couldn't list your repositories (${scopeRepos.message}), so only "All my repositories" is offered.`}
                  </span>
                )}
              </div>
              <div className="field">
                <span className="lbl">Permissions</span>
                <div style={{ display: "grid", gap: 8 }} data-perms="">
                  {AREAS.map(([k, label]) => (
                    <div className="perm" key={k}>
                      <span>{label}</span>
                      <select
                        className="sel"
                        data-perm={k}
                        aria-label={`${label} permission`}
                        value={perms[k]}
                        onChange={(e) => setPerms((p) => ({ ...p, [k]: e.target.value as Level }))}
                      >
                        <option value="none">No access</option>
                        <option value="read">Read</option>
                        <option value="write">Read and write</option>
                      </select>
                    </div>
                  ))}
                </div>
                <label className="perm" data-perm-create-repos="">
                  <span>
                    Create repositories
                    <span className="hint" style={{ display: "block" }}>
                      {canCreateRepos
                        ? "Lets bit repo create make new repositories under your account."
                        : "Only a token for all your repositories can create them."}
                    </span>
                  </span>
                  <input
                    type="checkbox"
                    data-perm="create_repos"
                    aria-label="Create repositories"
                    checked={createRepos && canCreateRepos}
                    disabled={!canCreateRepos}
                    onChange={(e) => setCreateRepos(e.target.checked)}
                  />
                </label>
                {fields.permissions || fields.create_repos ? <span className="err-t">{fields.permissions ?? fields.create_repos}</span> : null}
              </div>
            </div>
          )}
          <div className="modal-f" data-tf-foot="">
            {secret ? (
              <button className="btn btn-dark btn-s" data-tf-done="">
                Done
              </button>
            ) : (
              <>
                <button type="button" className="btn btn-ghost btn-s" onClick={() => dialog.current?.close()}>
                  Cancel
                </button>
                <button className="btn btn-dark btn-s" disabled={creating}>
                  {creating ? "Creating…" : "Create token"}
                </button>
              </>
            )}
          </div>
        </form>
      </dialog>
      {confirmNode}
    </>
  );
}
