// Who can do what. A repository has one owner and its visibility; the API has no members,
// invitations or transfers yet, so the design's role pickers and Invite are not here.
import { Ico } from "@/module/app/components/Ico";
import { DeleteRepo } from "../components/DeleteRepo";
import { SettingsPage } from "../components/SettingsPage";
import type { Repo } from "../data.server";

export function AccessView({ repo }: { repo: Repo }) {
  const owner = repo.owner.username;
  const pub = repo.visibility === "public";
  return (
    <SettingsPage repo={repo} tab="access">
      <section className="panel raised" data-od-id="people">
        <div className="panel-h">
          <Ico n="user" />
          <h2>People with access</h2>
        </div>
        <div className="srow">
          <span className="av" style={{ width: 28, height: 28 }}>
            {owner[0]?.toUpperCase()}
          </span>
          <div>
            <p className="st1">{owner}</p>
          </div>
          <span className="pill">owner</span>
        </div>
        <div className="srow">
          <Ico n={pub ? "book" : "lock"} />
          <div>
            <p className="st1">{pub ? "Everyone else" : "Nobody else"}</p>
            <p className="st2">{pub ? "Anyone can see and clone it, and signed-in people can comment. Only the owner pushes." : "It is private: to other people it doesn't exist."}</p>
          </div>
          <span className="pill">{pub ? "read" : "none"}</span>
        </div>
      </section>
      {repo.viewer.can.includes("admin") ? (
        <section className="panel" style={{ borderColor: "var(--red-line)" }} data-od-id="danger">
          <div className="panel-h">
            <h2 style={{ color: "var(--red)" }}>Danger zone</h2>
          </div>
          <div className="srow">
            <div>
              <p className="st1">Delete repository</p>
              <p className="st2">Removes code, runs and change requests.</p>
            </div>
            <DeleteRepo owner={owner} repo={repo.name} />
          </div>
        </section>
      ) : null}
    </SettingsPage>
  );
}
