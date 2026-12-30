// Host routing for docs.lorx.space and bit.lorx.space, then the signed-in app gate.
// The session check only looks for a cookie; each page confirms it with the API.
import { NextResponse, type NextRequest } from "next/server";
import { NAV_BY_ROUTE } from "./module/app/routes";
import { ALL } from "./module/docs/nav";
import { SITE_ORIGIN, docsBaseForHost, isBitHost, isDocsHost, isLocalHost, resolveRequestHost } from "./module/public/hosts";

/** Mirrors RETURN_HEADER in lib/session.server.ts (which is server-only, so not imported here). */
const RETURN_HEADER = "x-lorx-return";

const SESSION_COOKIES = ["__Host-lorx_session", "lorx_session"];

/**
 * The signed-in app's pages: every route the design has, plus /new. /{owner} is not here: an
 * account's page is open to signed-out visitors, like its public repositories.
 */
const APP_PREFIXES = [...Object.keys(NAV_BY_ROUTE), "/new"];

const DOC_PAGES = new Set(ALL.map(([section, page]) => `${section}/${page}`));

function withPath(request: NextRequest, pathname: string, docsBase: string, host: string) {
  const headers = new Headers(request.headers);
  headers.set("x-lorx-path", pathname);
  headers.set("x-lorx-docs-base", docsBase);
  headers.set("x-lorx-host", host);
  return headers;
}

function redirect(url: string, status = 301) {
  return NextResponse.redirect(url, status);
}

/** Map a docs.lorx.space path onto the internal /docs route. */
function docsInternalPath(pathname: string): string | null {
  if (pathname === "/" || pathname === "") return "/docs";
  if (pathname === "/docs" || pathname.startsWith("/docs/")) return null;
  const clean = pathname.replace(/\/+$/, "");
  if (clean === "/llms.txt" || clean === "/sitemap.xml" || clean === "/manifest.webmanifest" || clean === "/site.webmanifest") return clean;
  const md = clean.match(/^\/([^/]+)\/([^/]+)\.md$/);
  if (md && DOC_PAGES.has(`${md[1]}/${md[2]}`)) return `/docs/${md[1]}/${md[2]}.md`;
  const page = clean.match(/^\/([^/]+)\/([^/]+)$/);
  if (page && DOC_PAGES.has(`${page[1]}/${page[2]}`)) return `/docs/${page[1]}/${page[2]}`;
  return null;
}

function publicDocsPath(pathname: string): string {
  if (pathname === "/docs" || pathname === "/docs/") return "/";
  if (pathname.startsWith("/docs/")) return pathname.slice("/docs".length) || "/";
  return pathname;
}

export function proxy(request: NextRequest) {
  // Do not trust a client-supplied x-lorx-host. The proxy writes that pin itself.
  const host = resolveRequestHost((name) => request.headers.get(name)) || request.nextUrl.host;
  const { pathname, search } = request.nextUrl;
  const docsBase = docsBaseForHost(host);

  if (isBitHost(host)) {
    if (pathname === "/" || pathname === "") return redirect(`${SITE_ORIGIN}/bit`);
    return NextResponse.next({ request: { headers: withPath(request, pathname, docsBase, host) } });
  }

  if (isDocsHost(host)) {
    if (pathname === "/docs" || pathname.startsWith("/docs/")) {
      return redirect(`https://docs.lorx.space${publicDocsPath(pathname)}${search}`);
    }
    const internal = docsInternalPath(pathname);
    if (internal) {
      const url = request.nextUrl.clone();
      url.pathname = internal;
      return NextResponse.rewrite(url, { request: { headers: withPath(request, internal.startsWith("/docs") ? internal : pathname, "", host) } });
    }
    // Marketing, sign-in, and the app live on lorx.space.
    return redirect(`${SITE_ORIGIN}${pathname}${search}`, 302);
  }

  if (!isLocalHost(host) && (pathname === "/docs" || pathname.startsWith("/docs/"))) {
    return redirect(`https://docs.lorx.space${publicDocsPath(pathname)}${search}`);
  }

  const inApp = APP_PREFIXES.some((p) => pathname === p || pathname.startsWith(`${p}/`));
  const forwardedPath = withPath(request, pathname, docsBase, host);
  if (!inApp) return NextResponse.next({ request: { headers: forwardedPath } });
  if (SESSION_COOKIES.some((name) => request.cookies.get(name)?.value)) {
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
  // Pages only: never the API proxy (/api/v1), static files or images.
  // /api/overview is a docs page, so it must still reach the host router.
  matcher: ["/((?!api/v1(?:/|$)|_next/|press/|fonts/|favicon|.*\\.(?:svg|png|jpg|jpeg|webp|ico|woff2?|css|js|webmanifest)$).*)"],
};
