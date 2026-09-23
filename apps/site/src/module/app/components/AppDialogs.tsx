import { Icon } from "./Icon";

const KEYS: [string, string[]][] = [
  ["Search or jump to", ["⌘", "K"]],
  ["Search", ["/"]],
  ["Go to dashboard", ["g", "d"]],
  ["Go to code", ["g", "r"]],
  ["Go to change requests", ["g", "c"]],
  ["Go to issues", ["g", "i"]],
  ["Go to actions", ["g", "a"]],
  ["Go to projects", ["g", "p"]],
  ["Go to inbox", ["g", "n"]],
  ["Search everything", ["g", "s"]],
  ["New issue", ["c"]],
  ["Switch theme", ["t"]],
];

/** The palette, shortcuts and new-repository dialogs from design-source/site/js/app.js. Wired by behaviors/app.ts. */
export function AppDialogs() {
  return (
    <>
      <dialog className="pal" id="pal" aria-label="Search or jump to">
        <div className="pal-in">
          <Icon id="i-search" />
          <label htmlFor="pq" className="sr-only">
            Search
          </label>
          <input id="pq" placeholder="Search repositories, issues, change requests or commands" autoComplete="off" />
        </div>
        <div className="pal-list" data-pal-list=""></div>
        <div className="pal-foot">
          <span>
            <kbd>↑</kbd> <kbd>↓</kbd> move
          </span>
          <span>
            <kbd>↵</kbd> open
          </span>
          <span>
            <kbd>esc</kbd> close
          </span>
          <span style={{ marginLeft: "auto" }}>
            <kbd>?</kbd> shortcuts
          </span>
        </div>
      </dialog>
      <dialog className="modal" id="keys" aria-labelledby="keys-t">
        <div className="modal-h">
          <h2 id="keys-t">Keyboard shortcuts</h2>
          <button className="icon-btn sm" data-close="" aria-label="Close">
            <Icon id="d-x" />
          </button>
        </div>
        <div className="modal-b">
          <div className="keys">
            {KEYS.map(([label, keys]) => (
              <div key={label}>
                <span>{label}</span>
                <span>
                  {keys.map((k) => (
                    <kbd className="k" key={k}>
                      {k}
                    </kbd>
                  ))}
                </span>
              </div>
            ))}
          </div>
        </div>
      </dialog>
      <dialog className="modal" id="new-repo" aria-labelledby="nr-t">
        <form method="dialog" data-new-repo="" noValidate>
          <div className="modal-h">
            <h2 id="nr-t">New repository</h2>
            <button type="button" className="icon-btn sm" data-close="" aria-label="Close">
              <Icon id="d-x" />
            </button>
          </div>
          <div className="modal-b">
            <div style={{ display: "grid", gridTemplateColumns: "150px minmax(0,1fr)", gap: "10px", alignItems: "end" }}>
              <div className="field">
                <label htmlFor="nr-o">Owner</label>
                <select id="nr-o" className="sel">
                  <option>hallelx2</option>
                  <option>lorx</option>
                  <option>design</option>
                </select>
              </div>
              <div className="field">
                <label htmlFor="nr-n">Name</label>
                <input id="nr-n" className="inp" placeholder="my-project" autoComplete="off" />
              </div>
            </div>
            <p className="err-t" data-nr-err="" hidden>
              Use letters, numbers, dots, dashes or underscores.
            </p>
            <div className="field">
              <label htmlFor="nr-d">
                Description{" "}
                <span className="muted" style={{ fontWeight: "400" }}>
                  optional
                </span>
              </label>
              <input id="nr-d" className="inp" />
            </div>
            <div className="field">
              <span className="lbl">Visibility</span>
              <label className="check">
                <input type="radio" name="vis" defaultChecked />
                <span>
                  Public<small>Anyone can see and clone it.</small>
                </span>
              </label>
              <label className="check">
                <input type="radio" name="vis" />
                <span>
                  Private<small>Only people and agents you give access.</small>
                </span>
              </label>
            </div>
            <div className="field">
              <span className="lbl">Start with</span>
              <label className="check">
                <input type="checkbox" defaultChecked />
                <span>A README</span>
              </label>
              <label className="check">
                <input type="checkbox" defaultChecked />
                <span>
                  <code>.lorx/ci.yml</code> from a template<small>You can change it in Workflows.</small>
                </span>
              </label>
            </div>
            <p className="muted" style={{ fontSize: "13px" }}>
              Importing? Create it empty, then <code>git push --mirror https://lorx.dev/owner/name.git</code>.
            </p>
          </div>
          <div className="modal-f">
            <button type="button" className="btn btn-ghost btn-s" data-close="">
              Cancel
            </button>
            <button className="btn btn-dark btn-s" value="ok">
              Create repository
            </button>
          </div>
        </form>
      </dialog>
    </>
  );
}
