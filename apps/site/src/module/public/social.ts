import type { Metadata } from "next";
import { DOCS_ORIGIN, SITE_ORIGIN } from "./hosts";

export const OG_ALT = "Lorx: Fast CI you can trust.";

export function socialImage(origin: string) {
  return {
    url: `${origin}/og.png`,
    width: 1200,
    height: 630,
    alt: OG_ALT,
    type: "image/png",
  };
}

export function socialMetadata(origin: string): Pick<Metadata, "openGraph" | "twitter"> {
  const image = socialImage(origin);
  return {
    openGraph: {
      images: [image],
    },
    twitter: {
      card: "summary_large_image",
      images: [image],
    },
  };
}

export const siteSocial = socialMetadata(SITE_ORIGIN);
export const docsSocial = socialMetadata(DOCS_ORIGIN);
