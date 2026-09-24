// Which X-Forwarded-For entry to believe, for the API proxy (src/app/api/v1/[...path]/route.ts).

/** The client's address as the trusted proxies saw it, or undefined when there are none. */
export function clientAddress(forwardedFor: string | null, hops: number): string | undefined {
  if (hops === 0) return undefined;
  const chain = (forwardedFor ?? "").split(",").map((s) => s.trim()).filter(Boolean);
  const entry = chain[chain.length - hops];
  // Only an address: anything else would let a client smuggle text into the API's header.
  return entry && /^[0-9a-fA-F.:]+$/.test(entry) ? entry : undefined;
}
