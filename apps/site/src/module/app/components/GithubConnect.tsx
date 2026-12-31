"use client";
// The parts of /settings/integrations/github a person presses: link their GitHub account, and run
// a repository on Lorx. The server checks again that they administer it on GitHub.
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState } from "react";
import type { components } from "@lorx/api";
import { api, LorxApiError, unwrap } from "@/lib/api";
import { connectGithubPath, repoPath } from "@/lib/paths";
import { messageOf } from "@/module/cr/client/mutate";
import { StepUpCancelled, useStepUp } from "./account/StepUp";
import { Ico } from "./Ico";

type Repo = components["schemas"]["GithubRepoOut"];

/** Linking adds a way into the account, so it asks for the password first (the id goes in the query). */
export function LinkGithubButton({ into }: { into?: string }) {
  const { confirmed } = useStepUp();
  const [err, setErr] = useState<string | null>(null);
  const link = async () => {
    setErr(null);
    try {
      const id = await confirmed();
      location.href = `/api/v1/auth/github/start?intent=link&step_up=${encodeURIComponent(id)}&return_to=${encodeURIComponent(connectGithubPath(into))}`;
    } catch (e) {
      if (!(e instanceof StepUpCancelled)) setErr("Couldn\u2019t confirm it\u2019s you. Try again.");
    }
  };
  return (
    <>
      <button type="button" className="btn pri" onClick={() => void link()}>
        <Ico n="github" />
        Link my GitHub account
      </button>
      {err ? (
        <p className="need-more err-t" role="alert">
          {err}
        </p>
      ) : null}
    </>
  );
}

/** `into`: the Lorx repository the person came from, to use instead of making one. */
export function GithubRepoRow({ repo, installation, into: from }: { repo: Repo; installation: number; into?: string }) {
  const router = useRouter();
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<{ at: Repo; repo: string; paused: boolean } | null>(null);
  const [err, setErr] = useState<{ text: string; useExisting: boolean } | null>(null);
  // What a press answered holds until the server's next list, which may say access was lost since.
  const now = done?.at === repo ? done : { repo: repo.access_lost ? null : (repo.lorx_repo ?? null), paused: repo.paused };
  const on = now.repo;

  const run = async (into = from) => {
    setBusy(true);
    setErr(null);
    try {
      const out = unwrap(await api().POST("/api/v1/github/repos", { body: { installation_id: installation, owner: repo.owner, name: repo.name, into } }));
      setDone({ at: repo, repo: out.repo, paused: !out.link.enabled });
      router.refresh();
    } catch (e) {
      setErr({ text: messageOf(e), useExisting: e instanceof LorxApiError && e.code === "name_taken" });
    } finally {
      setBusy(false);
    }
  };
  const [owner, name] = (on ?? "").split("/");

  return (
    <div className="srow" data-github-repo={repo.full_name}>
      <div>
        <p className="st1">
          <a href={`https://github.com/${repo.full_name}`} target="_blank" rel="noopener noreferrer">
            {repo.full_name}
          </a>
        </p>
        <p className="st2" role={err ? "alert" : undefined}>
          {err
            ? err.text
            : on
              ? now.paused
                ? `Paused in ${on}\u2019s GitHub settings, so nothing runs.`
                : "Pushes and pull requests run on Lorx."
              : repo.access_lost && repo.lorx_repo
                ? `Runs stopped when the app lost access. Connect it to ${repo.lorx_repo} again.`
                : repo.deleted_repo
                  ? `${repo.deleted_repo}, which you deleted, still holds this link. Restore it to use it again.`
                  : repo.taken
                    ? "Another Lorx repository already runs this one."
                    : `${repo.private ? "Private" : "Public"}${repo.archived ? " \u00b7 archived on GitHub" : ""}`}
        </p>
      </div>
      <span className="btns">
        {on ? (
          <Link className="btn ghost sm" href={repoPath(owner, name)}>
            Open {name}
          </Link>
        ) : err?.useExisting ? (
          <button type="button" className="btn sm" disabled={busy} onClick={() => void run(repo.name)}>
            {busy ? "Connecting\u2026" : `Use my ${repo.name}`}
          </button>
        ) : repo.taken ? null : (
          <button type="button" className="btn sm" disabled={busy} onClick={() => void run()} aria-label={`Run ${repo.full_name} on Lorx`}>
            {busy ? "Connecting\u2026" : repo.access_lost ? "Reconnect" : "Run on Lorx"}
          </button>
        )}
      </span>
    </div>
  );
}
