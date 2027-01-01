// The query string reaches the API as the browser sent it, on the real Workers runtime (#169).
// `next start` was always right; the Cloudflare adapter used to decode a query and join it again
// unencoded, so `run:anna/app#1` arrived as `run:anna/app` and live updates answered 422.
//
//   bunx opennextjs-cloudflare build && bun run test:worker-query
import { spawn } from "node:child_process";
import http from "node:http";
import { needFreePorts } from "./free-port.mjs";

const ROOT = new URL("..", import.meta.url).pathname;
const PORT = Number(process.env.SITE_PORT ?? 8797);
const BASE = `http://127.0.0.1:${PORT}`;
await needFreePorts(PORT);

// Stands in for lorx-server: answers with the address it was asked for.
const api = http.createServer((req, res) => {
  req.resume();
  res.setHeader("content-type", "application/json");
  res.end(JSON.stringify({ method: req.method, url: req.url }));
});
await new Promise((r) => api.listen(0, "127.0.0.1", r));
const apiOrigin = `http://127.0.0.1:${api.address().port}`;

let log = "";
const worker = spawn(
  "node_modules/.bin/wrangler",
  ["dev", "--port", String(PORT), "--ip", "127.0.0.1", "--infer-origin-from-routes=false", "--show-interactive-dev-session=false", "--var", `LORX_API_ORIGIN:${apiOrigin}`],
  { cwd: ROOT, env: { ...process.env, CI: "1", WRANGLER_SEND_METRICS: "false" }, detached: true },
);
worker.stdout.on("data", (d) => (log += d));
worker.stderr.on("data", (d) => (log += d));

const VALUES = {
  "a run's live topic": "run:anna/app#1",
  "two live topics": "repo:anna/app,cr:anna/app#12",
  "an ampersand": "R&D/notes.md",
  "a plus": "c++/main.cc",
  "a percent sign": "100%25.txt",
  "a space and an accent": "my café.txt",
  "an equals sign": "a=b",
};

let failures = 0;
const check = (ok, name, detail) => {
  if (!ok) failures++;
  console.log(`${ok ? "PASS" : "FAIL"} ${name}${ok ? "" : `: ${detail}`}`);
};

try {
  for (let i = 0; ; i++) {
    const up = await fetch(`${BASE}/api/v1/health`).then((r) => r.ok, () => false);
    if (up) break;
    if (i > 120 || worker.exitCode !== null) throw new Error(`the Worker did not start:\n${log.slice(-2000)}`);
    await new Promise((r) => setTimeout(r, 500));
  }
  for (const [name, value] of Object.entries(VALUES)) {
    for (const method of ["GET", "POST"]) {
      const res = await fetch(`${BASE}/api/v1/echo?path=${encodeURIComponent(value)}&after=1`, { method });
      const { url } = await res.json();
      const got = new URL(url, apiOrigin).searchParams;
      check(got.get("path") === value && got.get("after") === "1" && [...got].length === 2, `${method} ${name}`, `sent ${value}, the API got ${url}`);
    }
  }
  const many = await (await fetch(`${BASE}/api/v1/echo?label=a%26b&label=c`)).json();
  const labels = new URL(many.url, apiOrigin).searchParams.getAll("label");
  check(labels.join("|") === "a&b|c", "a repeated parameter keeps every value", many.url);
} finally {
  try {
    process.kill(-worker.pid, "SIGTERM");
  } catch {}
  api.close();
}
console.log(failures ? `\n${failures} failed` : "\nEvery query reaches the API unchanged.");
process.exit(failures ? 1 : 0);
