// The live repository settings pages, side by side under the Settings tab. Only pages that work
// on the API are listed; the design's other settings join as they go live.
import Link from "next/link";
import { repoRulesPath, repoRunnersPath } from "@/lib/paths";
import { Icon } from "@/module/app/components/Icon";

const PAGES = [
  ["rules", "Branch rules", repoRulesPath, "d-shield"],
  ["runners", "Runners", repoRunnersPath, "i-runner"],
] as const;

export function RepoSettingsNav({ owner, repo, active }: { owner: string; repo: string; active: (typeof PAGES)[number][0] }) {
  return (
    <nav className="snav sticky" aria-label="Repository settings" data-repo-settings-nav="">
      <div className="grp">Settings</div>
      {PAGES.map(([id, label, path, icon]) => (
        <Link key={id} href={path(owner, repo)} aria-current={active === id ? "page" : undefined}>
          <Icon id={icon} />
          {label}
        </Link>
      ))}
    </nav>
  );
}
