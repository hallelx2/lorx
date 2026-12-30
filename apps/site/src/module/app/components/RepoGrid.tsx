import Link from "next/link";
import { newRepoPath, repoPath } from "@/lib/paths";
import { statusWord } from "@/module/actions/format";
import { ago, exact } from "../format";
import type { RepoCard } from "../server/repo-cards";
import { Ico } from "./Ico";
import { runKind, St, Strip } from "./State";

function Card({ card, now, first }: { card: RepoCard; now: number; first: boolean }) {
  const { repo, language, run, github } = card;
  return (
    <Link className="rcard" href={repoPath(repo.owner.username, repo.name)} data-name={`${repo.name} ${repo.description}`.toLowerCase()}>
      <span className="rc-h">
        <span className={first ? "sq g" : "sq"}>{repo.name[0]?.toUpperCase()}</span>
        <b className="ell">{repo.name}</b>
        {github ? (
          <span className="src" title={`Linked to ${github} on GitHub`}>
            <Ico n="github" />
          </span>
        ) : null}
        <span className={repo.visibility === "private" ? "pill out" : "pill"}>{repo.visibility}</span>
      </span>
      <span className="rc-d">{repo.description || (repo.empty ? "Empty. Push to it to get started." : "No description.")}</span>
      <span className="rc-f">
        {language ? <span>{language}</span> : null}
        {run ? (
          <>
            <St kind={runKind(run)} label={`${run.workflow} #${run.number} ${statusWord(run.status).toLowerCase()}`} />
            <Strip run={run} />
          </>
        ) : (
          <span>{repo.empty ? "no pushes yet" : "no runs"}</span>
        )}
        <span className="m" title={`Updated ${exact(repo.updated_at)}`}>
          {ago(repo.updated_at, now)}
        </span>
      </span>
    </Link>
  );
}

export function RepoGrid({ cards, now, canCreate }: { cards: RepoCard[]; now: number; canCreate: boolean }) {
  return (
    <div className="rgrid" data-od-id="repos">
      {cards.map((c, i) => (
        <Card key={c.repo.id} card={c} now={now} first={i === 0} />
      ))}
      {canCreate ? (
        <Link className="rcard rnew" href={newRepoPath()}>
          <Ico n="plus" />
          <b>New repository</b>
          <span className="mono" style={{ fontSize: 11.5 }}>
            bit repo create --push
          </span>
        </Link>
      ) : null}
    </div>
  );
}
