// /{owner}/{repo}/actions/workflows: the repository's workflow files on its default branch, each
// with its latest run, what is wrong with it if that run could not plan it, and a button to run
// it now. The reference at the end says what the format supports today, and what it does not.
import Link from "next/link";
import { actionsPath, blobPath, runPath } from "@/lib/paths";
import { CodePage } from "@/module/code/components/CodePage";
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import type { Repo } from "@/module/code/data.server";
import type { WorkflowFile } from "../data.server";
import { ago, iconClass, iconOf, lookOf, statusWord, type Problem, type Run } from "../format";
import css from "../styles";
import { RunNow } from "../client/RunActions";

export type WorkflowsViewProps = { repo: Repo; workflows: WorkflowFile[]; recent: Run[]; now: number };

export function WorkflowsView({ repo, workflows, recent, now }: WorkflowsViewProps) {
  const owner = repo.owner.username;
  const name = repo.name;
  const canRun = repo.viewer.can.includes("push");
  const ref = repo.default_branch;
  return (
    <CodePage repo={repo} tab="actions" extraCss={css}>
      <Link href={actionsPath(owner, name)} className="back">
        <svg>
          <use href="#i-right" />
        </svg>
        All runs
      </Link>
      <div className="ph">
        <div>
          <h1>Workflows</h1>
          <p>
            The files in <code>.lorx/actions/</code> on <code>{ref}</code>. Every push plans each of them at the pushed commit.
          </p>
        </div>
      </div>

      {workflows.length ? (
        workflows.map((w) => {
          const last = recent.find((r) => r.workflow === w.name);
          const lastError = last?.status === "error" ? ((last.problems as Problem[]) ?? []) : [];
          const look = last ? lookOf(last.status) : null;
          return (
            <section key={w.path} className="box wf" id={`wf-${w.name}`}>
              <div className="wf-h">
                <h2>{w.name}</h2>
                <Link href={blobPath(owner, name, ref, w.path)}>
                  <code>{w.path}</code>
                </Link>
                {last && look ? (
                  <Link className="last" href={runPath(owner, name, last.number)}>
                    <svg className={iconClass(look)}>
                      <use href={`#${iconOf(look)}`} />
                    </svg>
                    #{last.number} {statusWord(last.status).toLowerCase()} · {ago(last.created_at, now)}
                  </Link>
                ) : (
                  <span className="last">No runs yet</span>
                )}
                <div className="r">
                  <Link className="btn btn-ghost btn-s" href={`${actionsPath(owner, name)}?workflow=${encodeURIComponent(w.name)}`}>
                    Runs
                  </Link>
                  {canRun ? <RunNow owner={owner} repo={name} workflow={w.name} branch={ref} label={`Run on ${ref}`} dark /> : null}
                </div>
              </div>
              {w.legacy ? (
                <div className="notice" style={{ margin: "14px 20px 0" }}>
                  <svg>
                    <use href="#d-clock" />
                  </svg>
                  <div>
                    <b>This file is in the old place.</b> Lorx still reads <code>.lorx/ci.yml</code> as the <code>ci</code> workflow;
                    move it to <code>.lorx/actions/ci.yml</code>, where each workflow is its own file.
                  </div>
                </div>
              ) : null}
              {lastError.length ? (
                <div className="problems" style={{ margin: "8px 0 0" }}>
                  {lastError.map((p, i) => (
                    <div key={i} className={`prow${p.severity === "warning" ? " warn" : ""}`}>
                      <svg>
                        <use href="#d-fail" />
                      </svg>
                      <div>
                        {p.message ?? JSON.stringify(p)} {p.line ? <code>line {p.line}</code> : null}
                      </div>
                    </div>
                  ))}
                </div>
              ) : null}
              {w.lines ? (
                <pre className="wf-src">
                  {w.lines.map((html, i) => (
                    <div className="ln" key={i}>
                      <span className="n">{i + 1}</span>
                      <span dangerouslySetInnerHTML={{ __html: html || " " }} />
                    </div>
                  ))}
                </pre>
              ) : (
                <div className="empty" style={{ padding: "20px" }}>
                  This file is too large or not text. <Link href={blobPath(owner, name, ref, w.path)}>Open it</Link>
                </div>
              )}
            </section>
          );
        })
      ) : (
        <section className="box">
          <div className="empty" style={{ padding: "32px" }}>
            <b>No workflows on {ref}</b>
            Add <code>.lorx/actions/ci.yml</code> and push. The example below runs tests on every push.
          </div>
        </section>
      )}

      <Reference />
      {canRun ? <StepUpDialog /> : null}
    </CodePage>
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
    <section className="box wf" id="format">
      <div className="wf-h">
        <h2>The workflow format</h2>
      </div>
      <div style={{ padding: "16px 20px", fontSize: "14px", lineHeight: 1.6 }}>
        <p style={{ marginBottom: "10px" }}>
          A workflow is a YAML file whose top-level keys are jobs. Jobs that need nothing run together; the rest wait for what
          they need. Check a file with <code>bit ci check</code>, see its plan with <code>bit ci graph</code>, and run it on
          your machine with <code>bit run</code> before you push.
        </p>
        <p style={{ marginBottom: "10px" }}>
          <b>A job takes:</b> <code>run</code> or <code>steps</code> (each a <code>name</code> and <code>run</code>),{" "}
          <code>needs</code>, <code>image</code> (run in a container), <code>runner</code> (a label a runner must have),{" "}
          <code>env</code>, <code>matrix</code>, <code>timeout</code>, <code>if</code>, <code>paths</code>, <code>branches</code>{" "}
          and <code>cache</code>.
        </p>
        <p style={{ marginBottom: "10px" }}>
          <b>The first failure ends the run:</b> jobs not started don&apos;t run, and running ones are stopped, so no
          machine time goes on a run that has already failed. Write <code>fail_fast: false</code> at the top of the file
          to keep going instead, and a failure then stops only the jobs that need it. (Being a setting,{" "}
          <code>fail_fast</code> can&apos;t name a job.)
        </p>
        <p style={{ marginBottom: "14px" }}>
          <b>Not yet:</b> <code>uses:</code> actions, <code>services</code>, <code>secrets</code> and <code>artifacts</code> (they are
          read but not provided yet), and <code>schedule</code> triggers (accepted, not fired yet). Without <code>image</code>, steps
          run in the runner machine&apos;s own shell with its tools.
        </p>
      </div>
      <pre className="wf-src" style={{ borderTop: "1px solid var(--line)" }}>
        {EXAMPLE.replace(/\n$/, "")
          .split("\n")
          .map((l, i) => (
            <div className="ln" key={i}>
              <span className="n">{i + 1}</span>
              <span>{l || " "}</span>
            </div>
          ))}
      </pre>
    </section>
  );
}
