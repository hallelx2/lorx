// /{owner}/{repo}/crs/new: open a change request, in the design's compare page (its markup and
// CSS), with the repository's real branches (GET /refs) and the real comparison of the pair
// (GET /compare): commits, files and whether there is anything to merge.
import css from "@/module/app/styles/compare";
import { AppPageBehaviors } from "@/module/app/behaviors/AppPageBehaviors";
import { Icon } from "@/module/app/components/Icon";
import type { LoadError } from "../data";
import { ago, plural, sha7 } from "../format";
import type { Comparison, Ref, Repo } from "../types";
import { LiveRepoHeader } from "../components/LiveRepoHeader";
import { NewCrForm, RefPicker } from "../client/NewCrForm";
import { StepUpDialog } from "../client/StepUpDialog";
import { Tabs } from "../client/Tabs";
import crCss from "../styles";

type Props = {
  repo: Repo;
  branches: Ref[];
  base: string;
  head?: string;
  comparison?: { data: Comparison; error?: undefined } | { data?: undefined; error: LoadError };
  openCount?: number;
};

/** A title from the branch: `feature/add-login` → "Add login". */
function fromBranch(b: string): string {
  const s = (b.split("/").pop() ?? b).replace(/[-_]+/g, " ").trim();
  return s ? s[0].toUpperCase() + s.slice(1) : b;
}

export function CrNewView({ repo, branches, base, head, comparison, openCount }: Props) {
  const owner = repo.owner.username;
  const c = comparison?.data;
  const same = !!head && head === base;
  const nothing = !!c && Number(c.ahead) === 0;
  const unrelated = !!c && !c.merge_base;
  const blocked = !head || same || !c || nothing || unrelated;
  const add = c?.files.reduce((s, f) => s + f.additions, 0) ?? 0;
  const del = c?.files.reduce((s, f) => s + f.deletions, 0) ?? 0;

  let status: React.ReactNode;
  if (branches.length < 2) status = <span className="status bad">{<Icon id="d-fail" />}Push a second branch to compare it with {base}.</span>;
  else if (!head) status = <span className="status">Pick the branch with your change.</span>;
  else if (same) status = <span className="status bad"><Icon id="d-fail" />These are the same branch. Pick two different ones.</span>;
  else if (comparison?.error) status = <span className="status bad"><Icon id="d-fail" />{comparison.error.message}</span>;
  else if (unrelated) status = <span className="status bad"><Icon id="d-fail" />{head} and {base} share no history, so they can’t be merged.</span>;
  else if (nothing) status = <span className="status bad"><Icon id="d-fail" />Nothing to compare: {base} already has everything in {head}.</span>;
  else if (c)
    status = (
      <span className="status ok" role="status">
        <Icon id="d-okc" />
        {plural(Number(c.ahead), "commit")} · {plural(c.files.length, "file")}
        {c.files_truncated ? "+" : ""} · <span className="add mono">+{add}</span> <span className="bad-t mono">−{del}</span>
      </span>
    );

  const firstCommits = c?.commits ?? [];
  const defaultTitle = firstCommits.length === 1 ? firstCommits[0].summary : head ? fromBranch(head) : "";
  const defaultBody = firstCommits.length === 1 ? firstCommits[0].body.trim() : firstCommits.length > 1 ? firstCommits.map((x) => `- ${x.summary}`).join("\n") : "";

  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css + crCss }} />
      <LiveRepoHeader repo={repo} rtab="crs" openCount={openCount} />
      <main id="main" className="wrap page">
        <div className="ph">
          <div>
            <h1>Open a change request</h1>
            <p>Pick what to merge into what. Lorx works out whether it merges cleanly as soon as it opens.</p>
          </div>
        </div>

        <RefPicker owner={owner} repo={repo.name} branches={branches.map((b) => ({ name: b.name, default: b.default }))} base={base} head={head} status={status} />

        <div className="cmp-grid" data-body="">
          <div style={{ minWidth: 0 }}>
            {head ? (
              <NewCrForm key={`${base}...${head}`} owner={owner} repo={repo.name} base={base} head={head} defaultTitle={defaultTitle} defaultBody={defaultBody} disabled={blocked} />
            ) : null}

            {c && !blocked ? (
              <section className="box" data-od-id="preflight">
                <div className="box-h">
                  Before you open<span className="count">what reviewers will see</span>
                </div>
                <div className="pre">
                  <div className="pre-row">
                    <Icon id="d-okc" className="ok" />
                    <div>
                      <b>
                        {plural(Number(c.ahead), "commit")} to merge into {base}
                      </b>
                      <small>
                        From the merge base <code>{sha7(c.merge_base)}</code>.{" "}
                        {Number(c.behind) > 0 ? `${base} has ${plural(Number(c.behind), "commit")} ${head} doesn’t; they don’t show as changes here.` : `${head} is up to date with ${base}.`}
                      </small>
                    </div>
                    <span></span>
                  </div>
                  <div className="pre-row">
                    <Icon id="d-wait" />
                    <div>
                      <b>Conflicts are checked when it opens</b>
                      <small>The change request shows whether it merges cleanly, and lets you resolve any conflicts in the browser.</small>
                    </div>
                    <span></span>
                  </div>
                </div>
              </section>
            ) : null}

            {c && !blocked ? (
              <Tabs
                style={{ marginTop: "26px" }}
                tabs={[
                  {
                    id: "commits",
                    label: (
                      <>
                        <Icon id="i-commit" />
                        Commits <span className="n">{Number(c.ahead)}</span>
                      </>
                    ),
                    panel: (
                      <section className="box rows" style={{ marginTop: "14px" }}>
                        {c.commits.map((x) => (
                          <div className="crow" key={x.sha}>
                            <Icon id="i-commit" />
                            <div>
                              <b style={{ fontWeight: 600 }}>{x.summary}</b>
                              <small>
                                {x.author.name} committed {ago(x.author.at)}
                              </small>
                            </div>
                            <code>{x.short_sha}</code>
                          </div>
                        ))}
                        {Number(c.ahead) > c.commits.length ? <div className="crow muted">And {Number(c.ahead) - c.commits.length} more.</div> : null}
                      </section>
                    ),
                  },
                  {
                    id: "files",
                    label: (
                      <>
                        <Icon id="d-file" />
                        Files changed <span className="n">{c.files.length}</span>
                      </>
                    ),
                    panel: (
                      <section className="box rows" style={{ marginTop: "14px" }}>
                        {c.files.map((f) => (
                          <div className="frow2" key={f.path}>
                            <Icon id="d-file" />
                            <span className="p">
                              {f.old_path && f.old_path !== f.path ? `${f.old_path} → ` : ""}
                              {f.path}
                              {f.status !== "modified" ? <span className="muted"> · {f.status}</span> : null}
                            </span>
                            <span className="ch">
                              {f.binary ? (
                                "binary"
                              ) : (
                                <>
                                  <span className="add">+{f.additions}</span> <span className="bad-t">−{f.deletions}</span>
                                </>
                              )}
                            </span>
                          </div>
                        ))}
                        {c.files_truncated ? <div className="frow2 muted">More files changed than can be listed here.</div> : null}
                      </section>
                    ),
                  },
                ]}
              />
            ) : null}
          </div>

          <aside className="meta-side sticky" data-od-id="cr-meta">
            <section>
              <h3>Branches</h3>
              <ul>
                {branches.slice(0, 12).map((b) => (
                  <li key={b.name}>
                    <Icon id="i-branch" />
                    <code style={{ fontSize: "12.5px" }}>{b.name}</code>
                    {b.default ? <span className="lb">default</span> : null}
                    {b.protected ? <Icon id="d-lock" /> : null}
                  </li>
                ))}
              </ul>
              {branches.length > 12 ? <p className="muted" style={{ fontSize: "12.5px", marginTop: "6px" }}>And {branches.length - 12} more in the pickers above.</p> : null}
            </section>
            <section>
              <h3>From the terminal</h3>
              <p className="muted" style={{ fontSize: "13px" }}>
                <code>bit cr create</code> pushes your branch and opens the change in one step.
              </p>
            </section>
          </aside>
        </div>
      </main>
      <StepUpDialog />
      <AppPageBehaviors page="cr-new" body={{ nav: "crs", rtab: "crs" }} />
    </>
  );
}
