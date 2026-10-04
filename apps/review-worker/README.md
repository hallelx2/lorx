# review-worker

The Lorx Review core (`crates/lorx-review`) running in a Cloudflare Worker (HAL-2092). It
proves the facts layer runs on Workers, and measures what it costs there. The review room
(HAL-2103) builds on it.

```
POST /diff   {"files": [{"path": "...", "before": "...", "after": "..."}], "full": false}
```

The response has the counts, the public API changes and the WebAssembly memory before and after.
`"full": true` adds the whole fact diff. Every request needs `authorization: Bearer <token>`
matching the `REVIEW_TOKEN` secret; without the secret the Worker refuses everything (503), so a
deploy can never be left open to run on the account's CPU.

## Run it

```sh
cargo install worker-build --locked      # once; needs clang with the wasm32 backend
echo "REVIEW_TOKEN=$(openssl rand -hex 16)" > .dev.vars   # local secret, gitignored
wrangler dev                             # builds with build.sh, serves on :8787
python3 payload.py commit 6f246af > /tmp/p.json
curl -X POST localhost:8787/diff -H "authorization: Bearer $(sed 's/.*=//' .dev.vars)" \
  -H 'content-type: application/json' --data-binary @/tmp/p.json
```

Deployed: `wrangler deploy`, then `wrangler secret put REVIEW_TOKEN`.

`payload.py tree HEAD` sends every file a language pack reads, as a whole-repo stress test.

## Measured (2026-10-04, deployed to workers.dev, then deleted)

| Payload | Files | Bytes | Facts | CPU time (Workers metrics) | Wasm memory |
|---|---|---|---|---|---|
| Commit 6f246af, before and after | 6 | 240 KB | 3,131 | 132 to 376 ms, median 207 (6 requests) | 7.8 → 8.9 MB |
| Whole repo at 56ba647 | 599 | 5.1 MB | 41,576 | 2,226 to 2,377 ms (2 requests) | 12.6 → 24.5 MB |

- **Size:** 6.03 MB uploaded, 1.26 MB gzipped (limit: 64 MiB).
- **Memory:** the wasm heap peaked at 24.5 MB on the whole repo, a fifth of the 128 MB isolate
  limit, and no file failed to parse.
- **CPU:** a typical change is a fraction of a second of CPU. A cold read of the whole repo fits
  in one request well within the 30 s default CPU limit. In practice facts are cached by blob id,
  so only changed files are ever read.
- For comparison, natively on a busy laptop (load 28 on 8 cores) the whole repo took 3.2 s of CPU,
  1.9 s of it in tree-sitter parsing. Wall-clock numbers from that machine were not usable.

A Worker cannot time its own computation (its clock only moves on I/O), so CPU time comes from
Workers Observability (`$workers.cpuTimeMs`).
