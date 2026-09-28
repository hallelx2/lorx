import repoCss from "@/module/app/styles/repo";
import { AppPageBehaviors } from "@/module/app/behaviors/AppPageBehaviors";
import type { Repo } from "../data.server";
import css from "../styles";
import { CodeRepoHeader } from "./CodeRepoHeader";

type Props = { repo: Repo; tab?: "code" | "crs" | "actions" | "settings"; extraCss?: string; children: React.ReactNode };

/**
 * One repository page: the design's repo styles plus ours, the live header, and <main id="main">.
 * AppPageBehaviors runs app.js's shared behaviour (menus, copy, clone tabs, palette, keyboard);
 * the page key "code" has no design script, so none of the design's mock data runs here.
 */
export function CodePage({ repo, tab = "code", extraCss, children }: Props) {
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: repoCss + css + (extraCss ?? "") }} />
      <CodeRepoHeader repo={repo} tab={tab} />
      <main id="main" className="wrap page">
        {children}
      </main>
      <AppPageBehaviors page="code" body={{ nav: tab === "actions" ? "actions" : "", rtab: tab }} />
    </>
  );
}
