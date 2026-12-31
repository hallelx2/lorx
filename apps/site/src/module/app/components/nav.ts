// Where a dashboard URL is: the repository it is in, if any, and its breadcrumbs. The shell's
// client parts share it, so the sidebar, the crumbs and the palette always agree.

/** First segments that are the app's own pages, not an account's name. */
const APP = new Set(["dashboard", "actions", "change-requests", "settings", "new", "device", "error"]);

const decode = (s: string) => {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
};

export type RepoRef = { owner: string; name: string };

/** The repository a path is in: `/{owner}/{repo}/…`. */
export function repoOf(pathname: string): RepoRef | null {
  const [owner, name] = pathname.split("/").filter(Boolean).map(decode);
  return owner && name && !APP.has(owner) ? { owner, name } : null;
}

export type Section = "code" | "crs" | "runs" | "review" | "settings";

export function sectionOf(pathname: string): Section {
  const [, , s] = pathname.split("/").filter(Boolean);
  if (s === "crs" || s === "cr") return "crs";
  if (s === "actions") return "runs";
  if (s === "review") return "review";
  if (s === "settings") return "settings";
  return "code";
}

export type Crumb = { text: string; href?: string };

const WORKSPACE: Record<string, Crumb[]> = {
  "/dashboard": [{ text: "Home" }],
  "/dashboard/repositories": [{ text: "Repositories" }],
  "/actions": [{ text: "All runs" }],
  "/change-requests": [{ text: "Change requests" }],
  "/new": [{ text: "New repository" }],
  "/settings/account": [{ text: "Settings" }],
  "/settings/runners": [{ text: "Runners" }],
  "/device": [{ text: "Sign in a device" }],
  "/settings/integrations": [{ text: "Integrations" }],
  "/settings/integrations/github": [{ text: "Integrations", href: "/settings/integrations" }, { text: "GitHub" }],
};

/** The crumbs for a path. `branch` is the repository's default branch, when the sidebar knows it. */
export function crumbsOf(pathname: string, username: string | undefined, branch?: string): Crumb[] {
  const segs = pathname.split("/").filter(Boolean).map(decode);
  const repo = repoOf(pathname);
  if (!repo) {
    const page = WORKSPACE[pathname.replace(/\/$/, "")];
    if (page) return username ? [{ text: username, href: "/dashboard" }, ...page] : page;
    return segs.length ? [{ text: segs[0] }] : [];
  }
  const root = `/${encodeURIComponent(repo.owner)}/${encodeURIComponent(repo.name)}`;
  const at = (...rest: Crumb[]): Crumb[] => [{ text: repo.name, href: root }, ...rest];
  const [, , s, a, b] = segs;
  switch (s) {
    case undefined:
      return [{ text: repo.owner, href: `/${encodeURIComponent(repo.owner)}` }, { text: repo.name }];
    case "blob":
    case "tree": {
      // A branch may hold slashes, so only the default branch is told apart from the path here.
      const rest = segs.slice(3).join("/");
      const path = branch && rest.startsWith(`${branch}/`) ? rest.slice(branch.length + 1) : null;
      const cut = path ? path.lastIndexOf("/") : -1;
      const last = (path ?? rest).split("/").at(-1) ?? "";
      if (!last || rest === branch) return at({ text: "Code" });
      return cut > 0 ? at({ text: path!.slice(0, cut) }, { text: last }) : at({ text: last });
    }
    case "commits":
      return at({ text: "Commits" });
    case "commit":
      return at({ text: "Commits", href: `${root}/commits` }, { text: (a ?? "").slice(0, 7) });
    case "branches":
      return at({ text: "Branches" });
    case "compare":
      return at({ text: "Compare" });
    case "crs":
      return a === "new" ? at({ text: "Change requests", href: `${root}/crs` }, { text: "New" }) : at({ text: "Change requests" });
    case "cr":
      return at({ text: "Change requests", href: `${root}/crs` }, { text: `#${a}` });
    case "actions":
      if (a === "runs" && b) return at({ text: "Runs", href: `${root}/actions` }, { text: `#${b}` });
      return a === "workflows" ? at({ text: "Runs", href: `${root}/actions` }, { text: "Workflows" }) : at({ text: "Runs" });
    case "review":
      return at({ text: "Review rules" });
    case "settings": {
      const page = { rules: "Branch rules", secrets: "Secrets", runners: "Runners", github: "GitHub link", access: "Access" }[a ?? ""];
      return page ? at({ text: "Settings", href: `${root}/settings` }, { text: page }) : at({ text: "Settings" });
    }
    default:
      return at({ text: s });
  }
}
