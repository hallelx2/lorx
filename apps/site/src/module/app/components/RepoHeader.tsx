import Link from "next/link";
import { route } from "../routes";
import { Icon, ME } from "./Icon";

const RTABS: [string, string, string, string, number?][] = [
  ["code", "Code", "repo.html", "i-code"],
  ["crs", "Change requests", "change-requests.html", "i-cr", 4],
  ["issues", "Issues", "issues.html", "d-issue", 12],
  ["actions", "Actions", "actions.html", "i-actions"],
  ["review", "Review", "settings-rules.html#review", "i-review"],
  ["settings", "Settings", "settings-general.html", "d-gear"],
];

type Props = { rtab: string; repo?: string; empty?: boolean; isPrivate?: boolean };

/**
 * Ported from the repo header template in design-source/site/js/app.js.
 * A `?repo=owner/name` query overrides the repo client-side (behaviors/app.ts), as in the design.
 */
export function RepoHeader({ rtab, repo = "lorx/lorx", empty, isPrivate }: Props) {
  const [ro, rn] = repo.split("/");
  return (
    <div className="rhead" data-od-id="repo-header">
      <div className="wrap">
        <div className="rhead-top">
          <div className="rname">
            {ro === "lorx" ? (
              <span className="av">
                <Icon id="d-mark" />
              </span>
            ) : (
              <img src={ME} alt="" style={{ width: "28px", height: "28px", borderRadius: "8px", objectFit: "cover" }} />
            )}
            <Link href={route("org.html")} className="own">
              {ro}
            </Link>
            <span className="sl">/</span>
            <Link href={route("repo.html")}>
              <b>{rn}</b>
            </Link>
            <span className="lb">{isPrivate ? "Private" : "Public"}</span>
          </div>
          <div className="rhead-acts">
            <button className="btn btn-ghost btn-xs" data-watch="">
              <Icon id="i-eye" />
              <span>Watch</span>
            </button>
            <button className="btn btn-ghost btn-xs" data-fork="">
              <Icon id="i-fork" />
              Fork <span className="muted">{empty ? 0 : 18}</span>
            </button>
            <button className="btn btn-ghost btn-xs" data-star-repo="" aria-pressed="false">
              <Icon id="i-star" />
              <span>Star</span> <span className="muted" data-star-n="">{empty ? 0 : 212}</span>
            </button>
            <div className="dd">
              <button className="btn btn-dark btn-xs" data-dd="m-clone" aria-expanded="false">
                <Icon id="i-code" />
                Clone
                <Icon id="d-chev-d" />
              </button>
              <div className="menu" id="m-clone" hidden style={{ minWidth: "400px", padding: "14px" }}>
                <div className="seg2" role="tablist" data-clone-tabs="" style={{ marginBottom: "12px" }}>
                  <button role="tab" aria-selected="true" data-v="https://lorx.dev/lorx/lorx.git">
                    HTTPS
                  </button>
                  <button role="tab" aria-selected="false" data-v="git@lorx.dev:lorx/lorx.git">
                    SSH
                  </button>
                  <button role="tab" aria-selected="false" data-v="bit clone lorx/lorx">
                    bit
                  </button>
                </div>
                <div style={{ display: "flex", gap: "8px" }}>
                  <input className="inp mono" readOnly data-clone-v="" defaultValue="https://lorx.dev/lorx/lorx.git" aria-label="Clone URL" />
                  <button
                    className="icon-btn sm"
                    data-copy-from="[data-clone-v]"
                    aria-label="Copy"
                    style={{ boxShadow: "inset 0 0 0 1px var(--line)", width: "40px", height: "40px" }}
                  >
                    <Icon id="d-copy" />
                  </button>
                </div>
                <p className="muted" style={{ fontSize: "12.5px", marginTop: "10px" }}>
                  It&apos;s plain git. Any client works; bit adds CI and review before you push.
                </p>
              </div>
            </div>
          </div>
        </div>
        <nav className="rtabs" aria-label="Repository">
          {RTABS.map(([k, t, h, ic, n]) => (
            <Link key={k} href={route(h)} aria-current={rtab === k ? "page" : undefined}>
              <Icon id={ic} />
              {t}
              {n && !empty ? <span className="n">{n}</span> : null}
            </Link>
          ))}
        </nav>
      </div>
    </div>
  );
}
