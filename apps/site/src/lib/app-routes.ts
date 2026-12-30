// The signed-in app's own pages, and where the handoff's page.html addresses go now.
//
// src/proxy.ts sends a visitor without a session cookie to sign in from any of these. /{owner}
// is not here: an account's page is open to signed-out visitors, like its public repositories.
export const APP_ROUTES = [
  "/dashboard",
  "/actions",
  "/change-requests",
  "/change-request",
  "/new",
  "/repo-new",
  "/run",
  "/workflows",
  "/profile",
  "/settings",
  "/device",
];

/** The design handoff linked its pages as page.html; old links keep working. */
export const HTML_REDIRECTS: Record<string, string> = {
  index: "/",
  product: "/product",
  pricing: "/pricing",
  docs: "/docs",
  about: "/about",
  company: "/company",
  register: "/register",
  dashboard: "/dashboard",
  repo: "/dashboard/repositories",
  "repo-new": "/new",
  "change-requests": "/change-requests",
  "change-request": "/change-requests",
  actions: "/actions",
  run: "/actions",
  workflows: "/actions",
  profile: "/profile",
  "settings-runners": "/settings/runners",
  "settings-account": "/settings/account",
  device: "/device",
};
