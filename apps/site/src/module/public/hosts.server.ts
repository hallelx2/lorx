import "server-only";
import { headers } from "next/headers";
import { docsBaseForHost, docsHref, resolveRequestHost, siteHref } from "./hosts";

export async function requestHost(): Promise<string> {
  const incoming = await headers();
  return resolveRequestHost((name) => incoming.get(name), true);
}

export async function docsBase(): Promise<string> {
  const header = (await headers()).get("x-lorx-docs-base");
  if (header !== null) return header;
  return docsBaseForHost(await requestHost());
}

export async function docsUrl(rest = ""): Promise<string> {
  return docsHref(await docsBase(), rest);
}

export async function marketingUrl(path: string): Promise<string> {
  return siteHref(await requestHost(), path);
}
