"use client";
// A repository home with no README (HAL-1638): the box where the README would be says so. Anyone
// who can push to the branch shown can write one here: a README.md seeded with the repository's
// name and description, committed to that branch through PUT …/contents, with the same rules as
// a push (a branch that takes changes only through change requests refuses, and says why).
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState } from "react";
import { Icon } from "@/module/app/components/Icon";
import { api, messageOf, send } from "@/module/cr/client/mutate";

const css = String.raw`
  .no-readme .readme-none { padding: 22px 20px; font-size: 14px; line-height: 1.6; color: var(--muted); }
  .no-readme .readme-none b { color: var(--fg); font-weight: 600; }
  .no-readme .acts { display: flex; flex-wrap: wrap; gap: 8px; padding: 0 20px 20px; }
  .no-readme form { display: grid; gap: 12px; padding: 0 20px 20px; }
  .no-readme textarea { width: 100%; min-height: 220px; padding: 12px 14px; border: 0; border-radius: 12px; background: var(--bg); box-shadow: inset 0 0 0 1px var(--line); font: 400 13px/1.65 var(--mono); color: var(--fg); resize: vertical; }
  .no-readme textarea:focus, .no-readme input:focus { outline: none; box-shadow: inset 0 0 0 1.5px var(--fg); }
  .no-readme .row2 { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 8px; align-items: center; }
  .no-readme .where { font-size: 12.5px; color: var(--muted); }
  .no-readme .where code { font-size: 12px; }
  .no-readme .readme-err { font-size: 13px; font-weight: 600; color: var(--down, #c0392b); }
  @media (max-width: 560px) { .no-readme .row2 { grid-template-columns: minmax(0, 1fr); } }
`;

function seed(repo: string, description: string | null | undefined) {
  return `# ${repo}\n\n${description?.trim() ? `${description.trim()}\n\n` : ""}## Getting started\n\n`;
}

export function NoReadme({
  owner,
  repo,
  description,
  branch,
  canPush,
}: {
  owner: string;
  repo: string;
  description?: string | null;
  /** The branch shown, or null when the page shows a tag or a commit (nothing to write to). */
  branch: string | null;
  canPush: boolean;
}) {
  const router = useRouter();
  const [open, setOpen] = useState(false);
  const [text, setText] = useState(() => seed(repo, description));
  const [message, setMessage] = useState("Add a README");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const writable = canPush && branch !== null;

  const commit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!branch) return;
    setBusy(true);
    setErr(null);
    try {
      await send((headers) =>
        api().PUT("/api/v1/repos/{owner}/{repo}/contents", {
          params: { path: { owner, repo } },
          headers,
          body: { path: "README.md", branch, content: text, message: message.trim() || "Add a README" },
        }),
      );
      router.refresh();
    } catch (e) {
      setErr(messageOf(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="box no-readme" data-od-id="readme" data-no-readme-box="" id="readme" style={{ marginTop: "20px" }}>
      <style dangerouslySetInnerHTML={{ __html: css }} />
      <div className="readme-h">
        <Icon id="i-doc" />
        No README
      </div>
      {!open ? (
        <>
          <p className="readme-none">
            <b>This repository has no README yet.</b> A README is the first thing people read here: what the project is, how to
            run it and how to help. Lorx shows the root&apos;s <code>README.md</code> on this page.
          </p>
          {writable ? (
            <div className="acts">
              <button type="button" className="btn btn-dark btn-s" data-add-readme="" onClick={() => setOpen(true)}>
                <Icon id="d-plus" />
                Add a README
              </button>
            </div>
          ) : null}
        </>
      ) : (
        <form onSubmit={commit} data-readme-form="">
          <p className="where">
            {"Commits "}
            <code>README.md</code>
            {" to "}
            <code>{branch}</code>
            {", as a push from you would: the branch's rules apply."}
          </p>
          <label className="sr-only" htmlFor="readme-text">
            README.md
          </label>
          <textarea id="readme-text" value={text} onChange={(e) => setText(e.target.value)} spellCheck autoFocus />
          <div className="row2">
            <label className="sr-only" htmlFor="readme-msg">
              Commit message
            </label>
            <input id="readme-msg" className="inp" value={message} onChange={(e) => setMessage(e.target.value)} placeholder="Commit message" />
            <div style={{ display: "flex", gap: "8px" }}>
              <button type="button" className="btn btn-ghost btn-s" onClick={() => setOpen(false)} disabled={busy}>
                Cancel
              </button>
              <button type="submit" className="btn btn-dark btn-s" disabled={busy || !text.trim()} data-commit-readme="">
                {busy ? "Committing…" : "Commit README.md"}
              </button>
            </div>
          </div>
          {err ? (
            <p className="readme-err" role="alert" data-readme-error="">
              {err}
            </p>
          ) : null}
          <p className="where">
            {"Rather use your terminal? Add the file and push it: "}
            <code>{"git add README.md && git commit -m 'Add a README' && git push"}</code>
            {". "}
            <Link href="/docs">More in the docs</Link>.
          </p>
        </form>
      )}
    </section>
  );
}
