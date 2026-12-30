// A cheap first gate for the signed-in app: no session cookie, no app page. It only checks the
// cookie is present (it cannot tell a revoked session from a live one); each page confirms with
// the API (requireSession), which is the authority.
import { NextResponse, type NextRequest } from "next/server";
import { NAV_BY_ROUTE } from "./module/app/routes";

/** Mirrors RETURN_HEADER in lib/session.server.ts (which is server-only, so not imported here). */
const RETURN_HEADER = "x-lorx-return";

const SESSION_COOKIES = ["__Host-lorx_session", "lorx_session"];

/**
 * The signed-in app's pages: every route the design has, plus /new. /{owner} is not here: an
 * account's page is open to signed-out visitors, like its public repositories.
 */
const APP_PREFIXES = [...Object.keys(NAV_BY_ROUTE), "/new"];

export function proxy(request: NextRequest) {
  const { pathname, search } = request.nextUrl;
  const inApp = APP_PREFIXES.some((p) => pathname === p || pathname.startsWith(`${p}/`));
  const forwardedPath = new Headers(request.headers);
  forwardedPath.set("x-lorx-path", pathname);
  if (!inApp) return NextResponse.next({ request: { headers: forwardedPath } });
  if (SESSION_COOKIES.some((name) => request.cookies.get(name)?.value)) {
    // The page confirms the session; if it has ended, it sends the visitor to sign in and back
    // here, query and all. Always set, so a client cannot supply its own.
    forwardedPath.set(RETURN_HEADER, pathname + search);
    return NextResponse.next({ request: { headers: forwardedPath } });
  }
  const url = request.nextUrl.clone();
  url.pathname = "/sign-in";
  url.search = `?return=${encodeURIComponent(pathname + search)}`;
  url.hash = "";
  return NextResponse.redirect(url);
}

export const config = {
  // Pages only: never the API proxy, static files or images.
  matcher: ["/((?!api/|_next/|press/|fonts/|favicon|.*\\.(?:svg|png|jpg|jpeg|webp|ico|woff2?|css|js)$).*)"],
};
