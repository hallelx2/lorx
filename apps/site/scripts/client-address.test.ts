// The API proxy's choice of client address (src/lib/client-address.ts): `bun test scripts/client-address.test.ts`.
// @ts-expect-error bun:test is Bun's own module; the site does not install Bun's type declarations.
import { describe, expect, test } from "bun:test";
import { clientAddress, platformAddress } from "../src/lib/client-address";

describe("platformAddress (a header the edge sets, e.g. CF-Connecting-IP)", () => {
  test("takes one IPv4 or IPv6 address", () => {
    expect(platformAddress("203.0.113.7")).toBe("203.0.113.7");
    expect(platformAddress(" 2001:db8::1 ")).toBe("2001:db8::1");
  });
  test("refuses a list, text or nothing", () => {
    expect(platformAddress("203.0.113.7, 198.51.100.1")).toBeUndefined();
    expect(platformAddress("evil\r\nx-lorx-relay-key: k")).toBeUndefined();
    expect(platformAddress("")).toBeUndefined();
    expect(platformAddress(null)).toBeUndefined();
  });
});

describe("clientAddress (X-Forwarded-For, counted from the right)", () => {
  test("no trusted hops forwards nothing", () => {
    expect(clientAddress("203.0.113.7", 0)).toBeUndefined();
  });
  test("one hop takes the entry the proxy appended, not the client's", () => {
    expect(clientAddress("6.6.6.6, 203.0.113.7", 1)).toBe("203.0.113.7");
  });
  test("refuses an entry that is not an address", () => {
    expect(clientAddress("6.6.6.6, not-an-ip", 1)).toBeUndefined();
  });
});
