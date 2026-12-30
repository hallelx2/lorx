import { AppPage } from "@/module/app/components/AppPage";
import type { Repo } from "../data.server";
import css from "../styles";
import { RepoHead, type RepoTab } from "./RepoHead";

type Props = { repo: Repo; tab?: RepoTab; extraCss?: string; openCrs?: number; children: React.ReactNode };

/** One repository page: the shared head and tabs, then the screen. */
export function CodePage({ repo, tab = "code", extraCss, openCrs, children }: Props) {
  return (
    <AppPage page="code" css={css + (extraCss ?? "")}>
      <RepoHead repo={repo} tab={tab} openCrs={openCrs} />
      {children}
    </AppPage>
  );
}
