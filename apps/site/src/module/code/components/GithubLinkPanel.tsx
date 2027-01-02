"use client";
// Links a Lorx repository to one on GitHub (PUT /api/v1/repos/{owner}/{repo}/github), pauses it,
// or unlinks it. The server checks that the installation covers the repository and that the
// owner's linked GitHub account administers it; its refusals show here in its own words.
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useEffect, useState } from "react";
import type { components } from "@lorx/api";
import { useConfirm } from "@/module/app/components/account/Confirm";
import { Ico } from "@/module/app/components/Ico";
import { exact } from "@/module/app/format";
import { connectGithubPath } from "@/lib/paths";
import { api, LorxApiError, messageOf, send } from "@/module/cr/client/mutate";

type LinkOut = components["schemas"]["GithubLinkOut"];

/** `mine`: the reader owns this repository, so the Connect GitHub list can link into it. */
export function GithubLinkPanel({ owner, repo, link, mine }: { owner: string; repo: string; link: LinkOut | null; mine: boolean }) {
  const router = useRouter();
  const [confirmNode, confirm] = useConfirm();
  const [full, setFull] = useState("");
  const [install, setInstall] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [failed, setFailed] = useState<{ id: string; event: string; error: string | null }[]>([]);
  const path = { owner, repo };

  const loadFailed = () => {
    if (!link) return;
    void api()
      .GET("/api/v1/repos/{owner}/{repo}/github/deliveries", { params: { path } })
      .then((r) => {
        if (r.error || !r.data) {
          setErr("Could not load failed deliveries.");
          return;
        }
        setFailed(r.data.map((d) => ({ id: d.id, event: d.event, error: d.error ?? null })));
      })
      .catch(() => setErr("Could not load failed deliveries."));
  };

  useEffect(() => {
    loadFailed();
    // The list is for this repository's current link.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [link, owner, repo]);

  const run = async (what: () => Promise<unknown>) => {
    setBusy(true);
    setErr(null);
    try {
      await what();
      loadFailed();
      router.refresh();
    } catch (e) {
      if (!(e instanceof LorxApiError && e.code === "step_up_cancelled")) setErr(messageOf(e));
    } finally {
      setBusy(false);
    }
  };
  const put = (body: components["schemas"]["GithubLinkRequest"]) =>
    run(() => send((headers) => api().PUT("/api/v1/repos/{owner}/{repo}/github", { params: { path }, headers, body })));

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    const m = /^(?:https:\/\/github\.com\/)?([^/\s]+)\/([^/\s]+?)(?:\.git)?\/?$/.exec(full.trim());
    const id = Number(/(\d+)\/?$/.exec(install.trim())?.[1]);
    if (!m) return setErr("Write the GitHub repository as owner/name.");
    if (!id) return setErr("The installation id is the number at the end of the app's settings address on GitHub.");
    void put({ owner: m[1], name: m[2], installation_id: id });
  };
  const unlink = async () => {
    if (!(await confirm({ title: `Unlink ${link!.full_name}?`, body: "Pushes and pull requests there stop starting runs here. Runs you already have stay.", yes: "Unlink" }))) return;
    void run(() => send((headers) => api().DELETE("/api/v1/repos/{owner}/{repo}/github", { params: { path }, headers })));
  };

  return (
    <section className="panel raised" data-od-id="github-link">
      <div className="panel-h">
        <Ico n="github" />
        <h2>GitHub link</h2>
        {link ? (
          <div className="r">
            <span className={link.enabled && !link.access_lost_at ? "dot" : "dot off"} /> {link.access_lost_at ? "no access" : link.enabled ? "on" : "paused"}
          </div>
        ) : null}
      </div>
      {link ? (
        <>
          {link.access_lost_at ? (
            <div className="note bad" role="status">
              <Ico n="warn" />
              <div>
                <b>Lorx can&apos;t reach {link.full_name}.</b> The app was removed or suspended on GitHub, so no runs start. <Link href={connectGithubPath()}>Connect it again</Link>
              </div>
            </div>
          ) : null}
          <div className="srow">
            <div>
              <p className="st1">
                <a href={`https://github.com/${link.full_name}`} target="_blank" rel="noopener noreferrer">
                  {link.full_name}
                </a>
              </p>
              <p className="st2" title={exact(link.created_at)}>
                Its pushes and pull requests run here and report back as <code>Lorx / &lt;workflow&gt;</code> checks. Installation {String(link.installation_id)}.
              </p>
            </div>
            <button
              type="button"
              className="tog"
              role="switch"
              aria-checked={link.enabled}
              aria-label="Run this repository's CI on Lorx"
              disabled={busy}
              onClick={() => void put({ owner: link.owner, name: link.name, installation_id: link.installation_id, enabled: !link.enabled })}
            >
              <i />
            </button>
          </div>
          {failed.length ? (
            <div className="note bad" role="status">
              <Ico n="warn" />
              <div>
                <b>Lorx could not start CI for {failed.length === 1 ? "a push" : `${failed.length} pushes`}.</b>
                {failed.map((d) => (
                  <p key={d.id} className="st2">
                    {d.event}: {d.error ?? "no reason stored"}{" "}
                    <button
                      type="button"
                      className="btn ghost sm"
                      disabled={busy}
                      onClick={() =>
                        void run(() =>
                          send((headers) =>
                            api().POST("/api/v1/repos/{owner}/{repo}/github/deliveries/{id}/retry", {
                              params: { path: { ...path, id: d.id } },
                              headers,
                            }),
                          ),
                        )
                      }
                    >
                      Retry
                    </button>
                  </p>
                ))}
              </div>
            </div>
          ) : null}
          <div className="srow">
            <div>
              <p className="st1">Unlink</p>
              <p className="st2">Nothing on GitHub is changed.</p>
            </div>
            <button type="button" className="btn danger sm" disabled={busy} onClick={() => void unlink()}>
              Unlink
            </button>
          </div>
        </>
      ) : (
        <form className="stack" style={{ padding: 18 }} onSubmit={submit}>
          <p className="muted" style={{ fontSize: 13.5 }}>
            Run a GitHub repository&apos;s CI on Lorx.{" "}
            {mine ? (
              <>
                <Link href={connectGithubPath(repo)}>Connect GitHub and choose it from a list</Link>, or enter its details here.
              </>
            ) : (
              "Enter its details here."
            )}
          </p>
          <div className="fld">
            <label htmlFor="gh-r">GitHub repository</label>
            <input id="gh-r" className="inp mono" value={full} onChange={(e) => setFull(e.target.value)} placeholder="owner/name" autoCapitalize="none" spellCheck={false} required />
          </div>
          <div className="fld">
            <label htmlFor="gh-i">Installation id</label>
            <input id="gh-i" className="inp mono" value={install} onChange={(e) => setInstall(e.target.value)} placeholder="12345678" inputMode="numeric" required />
            <span className="hint">
              The number at the end of the app&apos;s page under GitHub → Settings → Applications: <code>/settings/installations/…</code>
            </span>
          </div>
          <div className="form-f">
            <button className="btn pri sm" disabled={busy || !full.trim() || !install.trim()}>
              <Ico n="link" />
              {busy ? "Linking…" : "Link repository"}
            </button>
          </div>
        </form>
      )}
      {err ? (
        <p className="need-more err-t" role="alert">
          {err}
        </p>
      ) : null}
      {confirmNode}
    </section>
  );
}
