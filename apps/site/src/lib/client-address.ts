// Which address to believe as the client's, for the API proxy (src/app/api/v1/[...path]/route.ts).

const ADDRESS = /^[0-9a-fA-F.:]+$/;

/**
 * The client's address from a header the platform in front of this site sets itself, such as
 * Cloudflare's CF-Connecting-IP: its edge overwrites whatever a client sent, so the value is the
 * address it accepted the connection from. Undefined when no header is configured, or it holds
 * anything but one address.
 */
export function platformAddress(value: string | null): string | undefined {
  const entry = (value ?? "").trim();
  return ADDRESS.test(entry) ? entry : undefined;
}

/** The client's address as the trusted proxies saw it, or undefined when there are none. */
export function clientAddress(forwardedFor: string | null, hops: number): string | undefined {
  if (hops === 0) return undefined;
  const chain = (forwardedFor ?? "").split(",").map((s) => s.trim()).filter(Boolean);
  const entry = chain[chain.length - hops];
  // Only an address: anything else would let a client smuggle text into the API's header.
  return entry && ADDRESS.test(entry) ? entry : undefined;
}
