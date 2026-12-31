// A throwaway Lorx with something on every screen, for the app's checks (e2e-app.mjs) and for
// looking at a change by hand: a real lorx-server, the site, an account, and repositories with
// history, a long README, workflows, runs from a real runner, change requests and an empty one.
// Everything lives in verify-out/app-local/ (gitignored) and is made afresh on each start.
// Needs `cargo build -p lorx-server` (or LORX_BIN), `bit` (or BIT_BIN) and `bun run build` first.
//
//   node scripts/app-local.mjs          # starts it, prints the address, runs until Ctrl-C
//   DEV=1 node scripts/app-local.mjs    # the site in `next dev`
import { execFileSync, spawn } from "node:child_process";
import { createWriteStream, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
export const DIR = join(ROOT, "verify-out/app-local");
export const STATE = join(DIR, "state.json");
const API_PORT = 4096;
const SSH_PORT = 4098;
const SITE_PORT = Number(process.env.SITE_PORT ?? 4097);
export const SITE = `http://localhost:${SITE_PORT}`;
const HOST = `http://127.0.0.1:${API_PORT}`;
const LORX = process.env.LORX_BIN ?? join(ROOT, "../../target/debug/lorx");
const BIT = process.env.BIT_BIN ?? "bit";
const PASSWORD = "a sensible passphrase"; // of a throwaway account on this machine only

const README = `# relay

[![runs](docs/badge.svg)](/ann/relay/actions)

A small queue that **retries with backoff** and never delivers a message twice. One binary, one file of state.

## Install

\`\`\`sh
curl -fsSL https://relay.example/install.sh | sh
relay serve --data ./relay.db
\`\`\`

> [!NOTE]
> The data file is locked while the server runs. Use \`relay export\` to copy it.

> [!WARNING]
> Changing \`retry.max\` applies to messages already waiting.

## Configure

| Key | Default | What it does |
|:--|:--|--:|
| \`retry.max\` | 8 | Attempts before a message is set aside |
| \`retry.base\` | 250ms | The first wait, doubled each time |
| \`dedupe.window\` | 24h | How long an id is remembered |

### A config file

\`\`\`yaml
listen: 127.0.0.1:7070
retry:
  max: 8      # then it goes to the dead-letter queue
  base: 250ms
\`\`\`

> [!TIP]
> Run \`relay check\` before you restart.

## Roadmap

- [x] Backoff with jitter
- [x] Dead-letter queue
- [ ] Priorities

> Deliver once, or say why not.

## Licence

MIT. See [LICENSE](LICENSE) and [the queue](src/queue.rs).
`;
const QUEUE = `//! The queue: messages wait in due order, and an id is taken once.
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

/// One message, and how often it was tried.
#[derive(Debug, Clone)]
pub struct Message {
    pub id: String,
    pub body: Vec<u8>,
    pub attempts: u32,
}

#[derive(Default)]
pub struct Queue {
    due: BTreeMap<Instant, Vec<Message>>,
    seen: HashSet<String>,
}

impl Queue {
    /// Takes a message, unless one with its id was taken before.
    pub fn push(&mut self, m: Message, now: Instant) -> bool {
        if !self.seen.insert(m.id.clone()) {
            return false;
        }
        self.due.entry(now).or_default().push(m);
        true
    }

    /// Puts a failed message back, later each time.
    pub fn retry(&mut self, mut m: Message, now: Instant) {
        m.attempts += 1;
        let wait = Duration::from_millis(250) * 2u32.pow(m.attempts.min(10));
        self.due.entry(now + wait).or_default().push(m);
    }
}
`;
const CI = `lint: 'echo "0 warnings"; sleep 1'

build:
  needs: [lint]
  steps:
    - name: compile
      run: |
        for c in relay-core relay-store relay; do echo "   Compiling $c v0.4.1"; sleep 1; done
        echo "    Finished release profile"
    - name: size
      run: wc -c src/queue.rs

test:
  needs: [lint]
  steps:
    - name: unit
      run: |
        echo "test queue::push_takes_an_id_once ... ok"
        echo "test queue::retry_waits_longer ... ok"
        if grep -q FIXME src/*.rs; then echo "error: a FIXME is left in src"; exit 1; fi

docs:
  paths: ["docs/**"]
  run: echo "built 4 pages"

package:
  needs: [build, test]
  run: echo "relay-0.4.1.tar.gz"
`;
const FILES = {
  "README.md": README,
  LICENSE: "MIT License\n\nCopyright (c) Ann Weaver\n",
  "Cargo.toml": '[package]\nname = "relay"\nversion = "0.4.1"\nedition = "2024"\n',
  "docs/badge.svg": '<svg xmlns="http://www.w3.org/2000/svg" width="96" height="20"><rect width="96" height="20" fill="#0a0a0a"/><text x="10" y="14" fill="#fff" font-size="11" font-family="sans-serif">runs: passing</text></svg>\n',
  "docs/guide.md": "# Guide\n\nStart the server, then push a message.\n",
  "src/main.rs": 'mod queue;\nmod store;\n\nfn main() {\n    println!("relay {}", env!("CARGO_PKG_VERSION"));\n}\n',
  "src/store.rs": "//! Where messages are kept between restarts.\npub struct Store;\n",
  "web/index.ts": 'export const poll = async (url: string) => (await fetch(url)).json();\n',
};

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export async function start() {
  for (const url of [HOST, SITE]) if (await fetch(url).then(() => true, () => false)) throw new Error(`something is already listening on ${url}`);
  rmSync(DIR, { recursive: true, force: true });
  mkdirSync(DIR, { recursive: true });
  const kids = [];
  const stop = () => kids.forEach((k) => k.kill());
  try {
    writeFileSync(join(DIR, "master.key"), randomBytes(32).toString("hex"), { mode: 0o600 });
    writeFileSync(join(DIR, "lorx.toml"), `listen = "127.0.0.1:${API_PORT}"\npublic_url = "${HOST}"\nweb_url = "${SITE}"\n[ssh]\nlisten = "127.0.0.1:${SSH_PORT}"\n[secrets]\nmaster_key_file = "${join(DIR, "master.key")}"\n[auth]\nbreach_check = false\nstep_up_grace_secs = 0\ncookie_secure = false\nproxy_hops = 1\n`);
    let log = "";
    const file = createWriteStream(join(DIR, "server.log"));
    const api = spawn(LORX, ["serve", "--config", join(DIR, "lorx.toml"), "--data", join(DIR, "data")], { stdio: ["ignore", "pipe", "pipe"] });
    for (const s of [api.stdout, api.stderr]) s.on("data", (d) => ((log += d), file.write(d)));
    kids.push(api);
    kids.push(spawn(join(ROOT, "node_modules/.bin/next"), [process.env.DEV ? "dev" : "start", "-p", String(SITE_PORT)], { cwd: ROOT, stdio: "ignore", env: { ...process.env, LORX_API_ORIGIN: HOST } }));
    for (let i = 0; !(await fetch(`${SITE}/api/v1/health`).then((r) => r.ok, () => false)); i++) {
      if (i > 120) throw new Error(`the servers did not start (${join(DIR, "server.log")})`);
      await sleep(500);
    }

    // The account, through the API as the site's client calls it.
    const jar = new Map();
    const call = async (method, path, body, headers = {}) => {
      const h = { cookie: [...jar].map(([k, v]) => `${k}=${v}`).join("; "), origin: SITE, ...headers };
      if (method !== "GET") h["x-csrf-token"] = (await call("GET", "/auth/csrf")).json.token;
      h.cookie = [...jar].map(([k, v]) => `${k}=${v}`).join("; ");
      if (body !== undefined) h["content-type"] = "application/json";
      const r = await fetch(`${SITE}/api/v1${path}`, { method, headers: h, body: body === undefined ? undefined : JSON.stringify(body) });
      for (const c of r.headers.getSetCookie()) {
        const [k, ...v] = c.split(";")[0].split("=");
        jar.set(k, v.join("="));
      }
      const text = await r.text();
      let json = null;
      try {
        json = JSON.parse(text);
      } catch {}
      return { status: r.status, json };
    };
    const must = async (want, ...args) => {
      const r = await call(...args);
      if (r.status !== want) throw new Error(`${args[0]} ${args[1]} answered ${r.status}: ${JSON.stringify(r.json)}`);
      return r.json;
    };
    const stepped = async () => ({ "x-lorx-step-up": (await must(200, "POST", "/auth/step-up", { password: PASSWORD })).step_up_id });
    const email = "ann@lorx.test";
    await call("POST", "/auth/signup", { kind: "personal", name: "Ann Weaver", username: "ann", email, password: PASSWORD, plan: "free", accept_terms: true });
    let code;
    for (let i = 0; i < 40 && !code; i++) {
      code = [...log.replace(/\x1b\[[0-9;]*m/g, "").matchAll(/to=ann@lorx\.test[^\n]*?(\d{6}) is your Lorx code/g)].pop()?.[1];
      if (!code) await sleep(250);
    }
    const v = await call("POST", "/auth/verify-email", { email, code });
    if (v.status >= 300) throw new Error(`verify-email answered ${v.status}: ${JSON.stringify(v.json)}`);

    const repos = [
      ["relay", "public", "A small queue that retries with backoff and never delivers twice."],
      ["notes", "private", "Where I keep things."],
      ["site", "public", ""],
      ["fresh", "private", "Nothing pushed yet."],
    ];
    for (const [name, visibility, description] of repos) await must(201, "POST", "/repos", { name, visibility, description, init_readme: name === "site" });

    // History, pushed with a token over HTTP.
    const pat = await must(201, "POST", "/user/tokens", { name: "laptop", expires_in_days: 7, repo_scope: "all_mine", permissions: { code: "write", runs: "write" } }, await stepped());
    writeFileSync(join(DIR, "askpass.sh"), '#!/bin/sh\ncase "$1" in Username*) echo ann ;; *) echo "$LORX_PUSH_TOKEN" ;; esac\n', { mode: 0o700 });
    const work = join(DIR, "relay");
    const git = (args, days = 0) => {
      const date = new Date(Date.now() - days * 86400_000 - 60_000).toISOString();
      return execFileSync("git", ["-C", work, "-c", "user.name=Ann Weaver", "-c", `user.email=${email}`, "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", ...args], {
        env: { ...process.env, GIT_ASKPASS: join(DIR, "askpass.sh"), GIT_TERMINAL_PROMPT: "0", LORX_PUSH_TOKEN: pat.secret, GIT_AUTHOR_DATE: date, GIT_COMMITTER_DATE: date },
        stdio: ["ignore", "pipe", "pipe"],
      }).toString();
    };
    const put = (path, text) => (mkdirSync(dirname(join(work, path)), { recursive: true }), writeFileSync(join(work, path), text));
    const commit = (msg, days) => (git(["add", "-A"]), git(["commit", "-qm", msg], days));
    mkdirSync(work);
    git(["init", "-q", "-b", "main"]);
    git(["remote", "add", "origin", `${HOST}/ann/relay.git`]);
    put("LICENSE", FILES.LICENSE);
    put("Cargo.toml", FILES["Cargo.toml"]);
    put("src/main.rs", FILES["src/main.rs"]);
    commit("Start relay", 6);
    put("src/queue.rs", QUEUE.replace(/\n    \/\/\/ Puts a failed[\s\S]*?\n    }\n/, ""));
    commit("Take each message id once", 5);
    put("src/store.rs", FILES["src/store.rs"]);
    put("web/index.ts", FILES["web/index.ts"]);
    commit("Keep messages between restarts\n\nThe store is one file, so a copy of it is a backup.", 3);
    put("README.md", FILES["README.md"]);
    put("docs/badge.svg", FILES["docs/badge.svg"]);
    put("docs/guide.md", FILES["docs/guide.md"]);
    commit("Write the README and a guide", 1);
    git(["push", "-q", "origin", "main"]);

    // A runner, then pushes that make runs: one passes, one is mostly cached, one fails.
    const rr = await must(201, "POST", "/user/runners/registration-token", {}, await stepped());
    const env = { ...process.env, XDG_CONFIG_HOME: join(DIR, "runner/config"), XDG_DATA_HOME: join(DIR, "runner/data"), XDG_CACHE_HOME: join(DIR, "runner/cache"), LORX_RUNNER_TOKEN: rr.token };
    execFileSync(BIT, ["runner", "register", HOST, "--name", "workshop"], { env, stdio: "ignore" });
    const { LORX_RUNNER_TOKEN: _, ...runEnv } = env;
    kids.push(spawn(BIT, ["runner", "run"], { env: runEnv, stdio: "ignore" }));
    const settled = async (n) => {
      for (let i = 0; i < 150; i++) {
        const { items } = await must(200, "GET", "/repos/ann/relay/runs?limit=50");
        if (items.length >= n && items.every((r) => !["queued", "running"].includes(r.status))) return items;
        await sleep(400);
      }
      throw new Error("the runs did not finish");
    };
    put(".lorx/actions/ci.yml", CI);
    commit("Run CI on every push", 0.4);
    git(["push", "-q", "origin", "main"]);
    await settled(1);
    git(["commit", "-q", "--allow-empty", "-m", "Tag 0.4.1"], 0.3);
    git(["push", "-q", "origin", "main"]);
    await settled(2);

    // Change requests: one to review, a failing one, a merged one.
    git(["switch", "-qc", "retry-backoff"]);
    put("src/queue.rs", QUEUE);
    put("docs/guide.md", `${FILES["docs/guide.md"]}\nA failed message waits longer each time.\n`);
    commit("Wait longer after each failed attempt", 0.2);
    git(["push", "-q", "origin", "retry-backoff"]);
    const cr = await must(201, "POST", "/repos/ann/relay/crs", {
      head: "retry-backoff",
      title: "Wait longer after each failed attempt",
      body: "A message that failed went straight back to the front of the queue.\n\n- waits 250 ms, then doubles\n- stops growing after ten attempts\n\n> [!NOTE]\n> Messages already waiting keep their time.",
    });
    await must(201, "POST", `/repos/ann/relay/crs/${cr.number}/comments`, { body: "Should this be capped lower?", anchor: { path: "src/queue.rs", line: 32 } });
    await must(201, "POST", `/repos/ann/relay/crs/${cr.number}/comments`, { body: "Ran it against yesterday's log: no message is delivered twice." });
    git(["switch", "-qc", "store-fixme", "main"]);
    put("src/store.rs", `${FILES["src/store.rs"]}// FIXME: fsync\n`);
    commit("Sync the store to disk", 0.1);
    git(["push", "-q", "origin", "store-fixme"]);
    await must(201, "POST", "/repos/ann/relay/crs", { head: "store-fixme", title: "Sync the store to disk", body: "", draft: true });
    git(["switch", "-qc", "typo", "main"]);
    put("docs/guide.md", FILES["docs/guide.md"].replace("push", "send"));
    commit("Say send, not push", 0.1);
    git(["push", "-q", "origin", "typo"]);
    const done = await must(201, "POST", "/repos/ann/relay/crs", { head: "typo", title: "Say send, not push", body: "" });
    const runs = await settled(3);
    const merged = await call("POST", `/repos/ann/relay/crs/${done.number}/merge`, { method: "merge" });
    if (merged.status >= 300) throw new Error(`merging answered ${merged.status}: ${JSON.stringify(merged.json)}`);
    git(["switch", "-q", "main"]);
    git(["pull", "-q", "origin", "main"]);
    git(["tag", "v0.4.1"]);
    git(["push", "-q", "origin", "v0.4.1"]);
    await settled(runs.length + 1);
    await call("PUT", "/repos/ann/relay/secrets/DEPLOY_TOKEN", { value: "not-a-real-secret" }, await stepped());

    writeFileSync(STATE, JSON.stringify({ site: SITE, user: "ann", repo: "relay", cr: cr.number, sha: git(["rev-parse", "main~3"]).trim(), cookies: [...jar].map(([name, value]) => ({ name, value, url: SITE })) }), { mode: 0o600 });
    return { stop, call, must, stepped, git, put, commit, settled };
  } catch (e) {
    stop();
    throw e;
  }
}
export const state = () => JSON.parse(readFileSync(STATE, "utf8"));

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { stop } = await start();
  console.log(`ready at ${SITE}, signed in with the cookies in ${STATE}`);
  for (const s of ["SIGINT", "SIGTERM"]) process.on(s, () => (stop(), process.exit(0)));
}
