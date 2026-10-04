export function expired() {
  throw new InvalidTokenError("expired");
}
