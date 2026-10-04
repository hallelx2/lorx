export function check(apiKey: string) {
  throw new Error(`invalid api key ${apiKey}`);
}
