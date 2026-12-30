import { Ico } from "./Ico";

const KEYS: [string, string[]][] = [
  ["Search or run a command", ["⌘", "K"]],
  ["Search", ["/"]],
  ["Collapse the sidebar", ["Ctrl", "\\"]],
  ["Go home", ["g", "d"]],
  ["Go to the code", ["g", "r"]],
  ["Go to change requests", ["g", "c"]],
  ["Go to runs", ["g", "a"]],
  ["Go to the commits", ["g", "h"]],
];

/** The command palette and the shortcuts, wired by behaviors/app.ts. */
export function AppDialogs({ username }: { username?: string }) {
  return (
    <>
      <dialog className="pal" id="pal" aria-label="Search or run a command" data-username={username ?? ""}>
        <div className="pal-in">
          <Ico n="search" />
          <label htmlFor="pq" className="sr-only">
            Search
          </label>
          <input id="pq" role="combobox" aria-expanded="true" aria-controls="pal-list" placeholder="Search repositories, pages and commands" autoComplete="off" />
        </div>
        <div className="pal-list" id="pal-list" role="listbox" aria-label="Results" data-pal-list="" />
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
        </div>
      </dialog>
      <dialog className="modal" id="keys" aria-labelledby="keys-t">
        <div className="modal-h">
          <h2 id="keys-t">Keyboard shortcuts</h2>
          <button className="iconbtn" data-close="" aria-label="Close">
            <Ico n="x" />
          </button>
        </div>
        <div className="modal-b">
          <div className="keys">
            {KEYS.map(([label, keys]) => (
              <div key={label}>
                <span>{label}</span>
                <span>
                  {keys.map((k) => (
                    <kbd key={k}>{k}</kbd>
                  ))}
                </span>
              </div>
            ))}
          </div>
        </div>
      </dialog>
    </>
  );
}
