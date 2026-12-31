import Link from "next/link";
import { newRepoPath } from "@/lib/paths";
import { AppPage, PageHead } from "../components/AppPage";
import { FindRepo } from "../components/FindRepo";
import { Ico } from "../components/Ico";
import { RepoGrid } from "../components/RepoGrid";
import { plural } from "../format";
import type { RepoCard } from "../server/repo-cards";

export function RepositoriesView({ cards, now }: { cards: RepoCard[]; now: number }) {
  const linked = cards.filter((c) => c.github).length;
  return (
    <AppPage page="repositories">
      <PageHead
        title="Repositories"
        sub={`${plural(cards.length, "repository", "repositories")}${linked ? ` · ${linked} linked to GitHub` : ""}`}
        acts={
          <>
            {cards.length > 3 ? <FindRepo /> : null}
            <Link className="btn pri sm" href={newRepoPath()}>
              <Ico n="plus" />
              New repository
            </Link>
          </>
        }
      />
      <RepoGrid cards={cards} now={now} canCreate />
      <p className="none" data-no-repos="" hidden>
        <b>No repository matches</b>
      </p>
    </AppPage>
  );
}
