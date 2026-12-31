// /{owner}/{repo}/actions/workflows: the repository's workflow files on its default branch, each
// with its latest run, what is wrong with it if that run could not plan it, and a button to run
// it now. The reference at the end says what the format supports today, and what it does not.
import Link from "next/link";
import { actionsPath, blobPath, repoPath, runPath } from "@/lib/paths";
import { AppPage, PageHead } from "@/module/app/components/AppPage";
import { Ico } from "@/module/app/components/Ico";
import { runKind, St } from "@/module/app/components/State";
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import type { Repo } from "@/module/code/data.server";
import type { WorkflowFile } from "../data.server";
import { ago, statusWord, type Problem, type Run } from "../format";
import { RunNow } from "../client/RunActions";

export type WorkflowsViewProps = { repo: Repo; workflows: WorkflowFile[]; recent: Run[]; now: number };

function Source({ title, lines, text }: { title: string; lines: string[]; text: string }) {
  return (
    <div className="cb">
      <div className="cb-top">
        <span className="cb-t">{title}</span>
        <button type="button" className="cb-cp" data-copy={text} data-copy-msg="Copied.">
          <Ico n="copy" />
          Copy
        </button>
      </div>
      <pre className="cb-body">
        {lines.map((html, i) => (
          <span className="cl" key={i}>
            <b>{i + 1}</b>
            <span dangerouslySetInnerHTML={{ __html: html || " " }} />
          </span>
        ))}
      </pre>
    </div>
  );
}

const plain = (html: string) =>
  html
    .replace(/<[^>]+>/g, "")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#(?:39|x27);/g, "'")
    .replace(/&amp;/g, "&");

export function WorkflowsView({ repo, workflows, recent, now }: WorkflowsViewProps) {
  const owner = repo.owner.username;
  const name = repo.name;
  const canRun = repo.viewer.can.includes("push");
  const ref = repo.default_branch;
  return (
    <AppPage page="runs">
      <PageHead
        eyebrow={<Link href={repoPath(owner, name)}>{name}</Link>}
        title="Workflows"
        sub={
          <>
            The files in <code>.lorx/actions/</code> on <code>{ref}</code>. Every push plans each of them at the pushed commit.
          </>
        }
        acts={
          <Link className="btn ghost sm" href={actionsPath(owner, name)}>
            <Ico n="runs" />
            All runs
          </Link>
        }
      />
      <div className="stack">
        {workflows.map((w) => {
          const last = recent.find((r) => r.workflow === w.name);
          const lastError = last?.status === "error" ? ((last.problems as Problem[]) ?? []) : [];
          return (
            <section key={w.path} className="panel wf" id={`wf-${w.name}`}>
              <div className="panel-h">
                <Ico n="file" />
                <h2>{w.name}</h2>
                {last ? (
                  <Link className="src" href={runPath(owner, name, last.number)}>
                    <St kind={runKind(last)} label={statusWord(last.status)} />#{last.number} {statusWord(last.status).toLowerCase()} · {ago(last.created_at, now)}
                  </Link>
                ) : (
                  <span className="src">no runs yet</span>
                )}
                <div className="r">
                  <Link className="btn ghost sm" href={`${actionsPath(owner, name)}?workflow=${encodeURIComponent(w.name)}`}>
                    Runs
                  </Link>
                  {canRun ? <RunNow owner={owner} repo={name} workflow={w.name} branch={ref} label={`Run on ${ref}`} /> : null}
                </div>
              </div>
              <div className="wf-b">
                {w.legacy ? (
                  <div className="note">
                    <Ico n="clock" />
                    <div>
                      <b>This file is in the old place.</b> Lorx still reads <code>.lorx/ci.yml</code> as the <code>ci</code> workflow; move it to{" "}
                      <code>.lorx/actions/ci.yml</code>, where each workflow is its own file.
                    </div>
                  </div>
                ) : null}
                {lastError.map((p, i) => (
                  <div key={i} className={p.severity === "warning" ? "note" : "note bad"}>
                    <Ico n="warn" />
                    <div>
                      {p.message ?? JSON.stringify(p)} {p.line ? <code>line {p.line}</code> : null}
                    </div>
                  </div>
                ))}
                {w.lines ? (
                  <Source title={w.path} lines={w.lines} text={w.lines.map(plain).join("\n")} />
                ) : (
                  <p className="faint-note">
                    This file is too large or not text. <Link href={blobPath(owner, name, ref, w.path)}>Open it</Link>
                  </p>
                )}
              </div>
            </section>
          );
        })}
        {workflows.length ? null : (
          <section className="panel none">
            <b>No workflows on {ref}</b>
            Add <code>.lorx/actions/ci.yml</code> and push. The example below runs tests on every push.
          </section>
        )}
        <Reference />
      </div>
      {canRun ? <StepUpDialog /> : null}
    </AppPage>
  );
}

const EXAMPLE = `# .lorx/actions/ci.yml: each top-level key is a job.
lint:
  image: rust:1-bookworm
  run: cargo clippy --workspace -- -D warnings

test:
  image: rust:1-bookworm
  needs: [lint]
  paths: ["crates/**", "Cargo.lock"]
  steps:
    - name: Unit tests
      run: cargo test --workspace
`;

function Reference() {
  return (
    <section className="panel wf" id="format">
      <div className="panel-h">
        <h2>The workflow format</h2>
      </div>
      <div className="wf-b prose">
        <p>
          A workflow is a YAML file whose top-level keys are jobs. Jobs that need nothing run together; the rest wait for what
          they need. Check a file with <code>bit ci check</code>, see its plan with <code>bit ci graph</code>, and run it on
          your machine with <code>bit run</code> before you push.
        </p>
        <p>
          <b>A job takes:</b> <code>run</code> or <code>steps</code> (each a <code>name</code> and <code>run</code>),{" "}
          <code>needs</code>, <code>image</code> (run in a container), <code>runner</code> (a label a runner must have),{" "}
          <code>env</code>, <code>matrix</code>, <code>timeout</code>, <code>if</code>, <code>paths</code>, <code>branches</code>{" "}
          and <code>cache</code>.
        </p>
        <p>
          <b>The first failure ends the run:</b> jobs not started don&apos;t run, and running ones are stopped, so no
          machine time goes on a run that has already failed. Write <code>fail_fast: false</code> at the top of the file
          to keep going instead, and a failure then stops only the jobs that need it. (Being a setting,{" "}
          <code>fail_fast</code> can&apos;t name a job.)
        </p>
        <p>
          <b>Not yet:</b> <code>uses:</code> actions, <code>services</code> and <code>artifacts</code> (they are
          read but not provided yet), and <code>schedule</code> triggers (accepted, not fired yet). Without <code>image</code>, steps
          run in the runner machine&apos;s own shell with its tools.
        </p>
        <Source title=".lorx/actions/ci.yml" lines={EXAMPLE.trimEnd().split("\n").map((l) => l.replace(/&/g, "&amp;").replace(/</g, "&lt;"))} text={EXAMPLE} />
      </div>
    </section>
  );
}
