// /new: create a repository. The design draws this as the "New repository" dialog
// (design-source/site/js/app.js); this page is the same form, fields and classes, on its own
// page. It posts to POST /api/v1/repos (behaviors/wired/repo-new.ts) and shows the server's field
// errors next to each field.
import Link from "next/link";
import { AppPageBehaviors } from "../behaviors/AppPageBehaviors";

export const newRepoMeta = { title: "New repository · Lorx", description: "" };

const css = String.raw`
  .nr-page { max-width: 640px; margin: 0 auto; }
  .nr-page h1 { font-size: 26px; font-weight: 650; letter-spacing: -0.02em; }
  .nr-page .l { margin-top: 6px; font-size: 15px; color: var(--muted); }
  .nr-page .box { margin-top: 24px; }
  .nr-page form { display: grid; grid-template-columns: minmax(0, 1fr); }
  .nr-page code { overflow-wrap: anywhere; }
  .nr-owner { display: grid; grid-template-columns: 180px minmax(0, 1fr); gap: 10px; align-items: end; }
  .nr-page .check input:disabled + span { opacity: .6; cursor: default; }
  .nr-page [data-err-form] { padding: 12px 14px; border-radius: 12px; background: color-mix(in srgb, var(--bad, #c33) 8%, var(--surface)); }
  @media (max-width: 560px) { .nr-owner { grid-template-columns: minmax(0, 1fr); } }
`;

export function NewRepoView({ username, gitOrigin }: { username: string; gitOrigin: string }) {
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css }} />
      <main id="main" className="wrap page">
        <div className="nr-page">
          <h1>{"New repository"}</h1>
          <p className="l">{"A repository holds your code and its full history. You can push to it as soon as it exists."}</p>
          <div className="box">
            <form data-new-repo-page="" noValidate>
              <div className="modal-b">
                <div className="nr-owner">
                  <div className="field">
                    <label htmlFor="nr-owner">{"Owner"}</label>
                    <select id="nr-owner" name="owner" className="sel" defaultValue={username}>
                      <option value={username}>{username}</option>
                    </select>
                  </div>
                  <div className="field">
                    <label htmlFor="nr-name">{"Name"}</label>
                    <input id="nr-name" name="name" className="inp" placeholder="my-project" autoComplete="off" autoFocus required maxLength={100} aria-describedby="nr-name-err" />
                  </div>
                </div>
                <p className="err-t" id="nr-name-err" data-err-for="name" hidden></p>
                <p className="err-t" data-err-for="owner" hidden></p>
                <div className="field">
                  <label htmlFor="nr-desc">
                    {"Description "}
                    <span className="muted" style={{ fontWeight: 400 }}>
                      {"optional"}
                    </span>
                  </label>
                  <input id="nr-desc" name="description" className="inp" maxLength={350} autoComplete="off" aria-describedby="nr-desc-err" />
                  <p className="err-t" id="nr-desc-err" data-err-for="description" hidden></p>
                </div>
                <div className="field" role="radiogroup" aria-labelledby="nr-vis">
                  <span className="lbl" id="nr-vis">
                    {"Visibility"}
                  </span>
                  <label className="check">
                    <input type="radio" name="visibility" value="public" defaultChecked />
                    <span>
                      {"Public"}
                      <small>{"Anyone can see and clone it."}</small>
                    </span>
                  </label>
                  <label className="check">
                    <input type="radio" name="visibility" value="private" />
                    <span>
                      {"Private"}
                      <small>{"Only you, and people and agents you give access."}</small>
                    </span>
                  </label>
                  <p className="err-t" data-err-for="visibility" hidden></p>
                </div>
                <div className="field">
                  <label htmlFor="nr-branch">
                    {"Default branch "}
                    <span className="muted" style={{ fontWeight: 400 }}>
                      {"optional"}
                    </span>
                  </label>
                  <input id="nr-branch" name="default_branch" className="inp mono" placeholder="main" autoComplete="off" aria-describedby="nr-branch-err" />
                  <p className="err-t" id="nr-branch-err" data-err-for="default_branch" hidden></p>
                </div>
                <div className="field">
                  <span className="lbl">{"Start with"}</span>
                  <label className="check">
                    <input type="checkbox" name="init_readme" defaultChecked />
                    <span>
                      {"A README"}
                      <small>{"Leave it off to push an existing project into an empty repository."}</small>
                    </span>
                  </label>
                  <label className="check">
                    <input type="checkbox" disabled />
                    <span>
                      <code>{".lorx/ci.yml"}</code>
                      {" from a template"}
                      <small>{"Not available yet: CI templates arrive with Lorx Actions."}</small>
                    </span>
                  </label>
                </div>
                <p className="muted" style={{ fontSize: "13px" }}>
                  {"Importing? Create it empty, then "}
                  <code>{`git push --mirror ${gitOrigin}/${username}/<name>.git`}</code>
                  {"."}
                </p>
                <p className="err-t" data-err-form="" role="alert" hidden></p>
              </div>
              <div className="modal-f">
                <Link href="/dashboard" className="btn btn-ghost btn-s">
                  {"Cancel"}
                </Link>
                <button type="submit" className="btn btn-dark btn-s">
                  {"Create repository"}
                </button>
              </div>
            </form>
          </div>
        </div>
      </main>
      <AppPageBehaviors page="repo-new" body={{ nav: "" }} />
    </>
  );
}
