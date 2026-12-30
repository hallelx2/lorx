// /new: create a repository. The form posts to POST /api/v1/repos (behaviors/wired/repo-new.ts)
// and shows the server's field errors next to each field. The design's "CI template" start is not
// offered: nothing writes one.
import Link from "next/link";
import { AppPage, PageHead } from "../components/AppPage";
import { Ico } from "../components/Ico";

export const newRepoMeta = { title: "New repository · Lorx", description: "" };

const Line = ({ children }: { children: React.ReactNode }) => (
  <span className="cl">
    <i className="p">$</i> {children}
  </span>
);

export function NewRepoView({ username, gitOrigin }: { username: string; gitOrigin: string }) {
  const cli = ["bit repo create my-project --push", "bit import github owner/name"];
  const mirror = `git push --mirror ${gitOrigin}/${username}/my-project.git`;
  return (
    <AppPage page="repo-new">
      <PageHead title="New repository" sub="Every repository is an ordinary git repository." />
      <div className="cols w-form">
        <form className="panel raised" data-new-repo-page="" noValidate>
          <div style={{ padding: 22 }} className="stack">
            <input type="hidden" name="owner" value={username} />
            <div className="fld">
              <label htmlFor="nr-name">Name</label>
              <div className="inp">
                <span className="mono faint">{username} /</span>
                <input id="nr-name" name="name" placeholder="my-project" autoComplete="off" autoCapitalize="none" spellCheck={false} autoFocus required maxLength={100} aria-describedby="nr-name-err" />
              </div>
              <p className="err on" id="nr-name-err" data-err-for="name" hidden />
              <p className="err on" data-err-for="owner" hidden />
            </div>
            <div className="fld">
              <label htmlFor="nr-desc">
                Description <em>optional</em>
              </label>
              <input id="nr-desc" name="description" className="inp" maxLength={350} autoComplete="off" aria-describedby="nr-desc-err" />
              <p className="err on" id="nr-desc-err" data-err-for="description" hidden />
            </div>
            <fieldset className="fld">
              <legend>Visibility</legend>
              <div className="opts">
                <label className="opt">
                  <input type="radio" name="visibility" value="public" defaultChecked />
                  <b>
                    <Ico n="book" />
                    Public
                  </b>
                  <span>Anyone can see and clone it.</span>
                </label>
                <label className="opt">
                  <input type="radio" name="visibility" value="private" />
                  <b>
                    <Ico n="lock" />
                    Private
                  </b>
                  <span>Only you can see it.</span>
                </label>
              </div>
              <p className="err on" data-err-for="visibility" hidden />
            </fieldset>
            <fieldset className="fld">
              <legend>Start with</legend>
              <div className="opts">
                <label className="opt">
                  <input type="radio" name="init_readme" value="" defaultChecked />
                  <b>Empty</b>
                  <span>Push what you have.</span>
                </label>
                <label className="opt">
                  <input type="radio" name="init_readme" value="on" />
                  <b>
                    <Ico n="file" />A README
                  </b>
                  <span>A first commit to clone and build on.</span>
                </label>
              </div>
            </fieldset>
            <div className="fld">
              <label htmlFor="nr-branch">
                Default branch <em>optional</em>
              </label>
              <input id="nr-branch" name="default_branch" className="inp mono" placeholder="main" autoComplete="off" autoCapitalize="none" spellCheck={false} aria-describedby="nr-branch-err" />
              <p className="err on" id="nr-branch-err" data-err-for="default_branch" hidden />
            </div>
            <p className="note bad" data-err-form="" role="alert" hidden />
            <div className="form-f">
              <Link className="btn ghost sm" href="/dashboard/repositories">
                Cancel
              </Link>
              <button type="submit" className="btn pri sm">
                Create repository
              </button>
            </div>
          </div>
        </form>
        <div className="stack">
          <div className="panel grid-bg" style={{ padding: 22 }}>
            <p className="eyebrow" style={{ marginBottom: 10 }}>
              Or from the terminal
            </p>
            <div className="cb">
              <div className="cb-top">
                <span className="cb-t">shell</span>
                <button type="button" className="cb-cp" data-copy={cli.join("\n")} data-copy-msg="Commands copied.">
                  <Ico n="copy" />
                  Copy
                </button>
              </div>
              <pre className="cb-body">
                <Line>
                  <i className="f">bit</i> repo create my-project <i className="k">--push</i>
                </Line>
                <Line>
                  <i className="f">bit</i> import github owner/name
                </Line>
              </pre>
            </div>
            <p className="eyebrow" style={{ margin: "18px 0 10px" }}>
              Moving one here
            </p>
            <div className="cb">
              <div className="cb-top">
                <span className="cb-t">create it empty, then</span>
                <button type="button" className="cb-cp" data-copy={mirror} data-copy-msg="Command copied.">
                  <Ico n="copy" />
                  Copy
                </button>
              </div>
              <pre className="cb-body">
                <Line>{mirror}</Line>
              </pre>
            </div>
          </div>
        </div>
      </div>
    </AppPage>
  );
}
