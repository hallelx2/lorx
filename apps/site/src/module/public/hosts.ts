/** Public hosts for the marketing site, docs, and the bit installer. */
export const SITE_ORIGIN = "https://lorx.space";
export const DOCS_ORIGIN = "https://docs.lorx.space";
export const BIT_ORIGIN = "https://bit.lorx.space";

export const INSTALL_SH = `${BIT_ORIGIN}/install.sh`;
export const INSTALL_PS1 = `${BIT_ORIGIN}/install.ps1`;
export const INSTALL_CMD = `curl -fsSL ${INSTALL_SH} | sh`;
export const INSTALL_PS_CMD = `irm ${INSTALL_PS1} | iex`;

export function hostnameOf(hostHeader: string | null | undefined): string {
  const raw = (hostHeader ?? "").trim().toLowerCase();
  if (raw.startsWith("[")) {
    const end = raw.indexOf("]");
    return end === -1 ? raw.slice(1) : raw.slice(1, end);
  }
  return raw.split(":")[0] ?? "";
}

/**
 * Host used for routing and links. Production uses `Host` only: a client can
 * send `X-Forwarded-Host`, and that must not change which site is served.
 * Local preview may ignore `Host`, so a forwarded host is accepted only when
 * `Host` itself is local. The proxy pins the result on `x-lorx-host`.
 */
export function resolveRequestHost(get: (name: string) => string | null | undefined, trustPin = false): string {
  if (trustPin) {
    const pinned = get("x-lorx-host");
    if (pinned) return pinned;
  }
  const host = get("host") ?? "";
  const forwarded = (get("x-forwarded-host") ?? "").split(",")[0]?.trim() ?? "";
  if (isLocalHost(host) && forwarded) return forwarded;
  return host || forwarded;
}

export function isDocsHost(hostHeader: string | null | undefined): boolean {
  return hostnameOf(hostHeader) === "docs.lorx.space";
}

export function isBitHost(hostHeader: string | null | undefined): boolean {
  return hostnameOf(hostHeader) === "bit.lorx.space";
}

export function isLocalHost(hostHeader: string | null | undefined): boolean {
  const host = hostnameOf(hostHeader);
  return host === "localhost" || host === "127.0.0.1" || host === "::1";
}

/** Where docs links should point for this request host. */
export function docsBaseForHost(hostHeader: string | null | undefined): string {
  if (isDocsHost(hostHeader)) return "";
  if (isLocalHost(hostHeader) || !hostnameOf(hostHeader)) return "/docs";
  return DOCS_ORIGIN;
}

/** Public docs URL. `rest` is "" for the docs home, or "section/page" with an optional .md suffix. */
export function docsHref(base: string, rest = ""): string {
  const path = rest.replace(/^\/+/, "");
  if (!base) return path ? `/${path}` : "/";
  if (base.startsWith("http")) return path ? `${base}/${path}` : `${base}/`;
  return path ? `${base}/${path}` : base;
}

/** Marketing, sign-in, and sign-up leave the docs host for lorx.space. */
export function siteHref(hostHeader: string | null | undefined, path: string): string {
  if (isDocsHost(hostHeader)) return `${SITE_ORIGIN}${path}`;
  return path;
}
