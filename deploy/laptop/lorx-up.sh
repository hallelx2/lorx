#!/usr/bin/env bash
# Runs the Lorx backend on this machine and puts it on the internet at the lorx-relay address
# (HAL-1527): temporary hosting until Lorx has a server of its own.
#
#   deploy/laptop/lorx-up.sh            # build, start, publish; Ctrl-C stops everything
#
# What it does:
#   1. builds `lorx` (release) and writes ~/.config/lorx/lorx.toml the first time;
#   2. starts `lorx serve` on 127.0.0.1:4040, data in ~/.local/share/lorx;
#   3. opens a Cloudflare quick tunnel to it and writes the tunnel's address to the relay's KV,
#      so https://lorx-relay.halleluyaholudele.workers.dev (and lorx.hallelx2.com's API) reach it;
#   4. on exit, stops both and clears the address, so the relay answers "not answering" at once.
#
# Needs: cargo, git 2.45+, cloudflared, npx (wrangler, logged in to the Cloudflare account).
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
RELAY_URL="https://lorx-relay.halleluyaholudele.workers.dev"
WEB_URL="https://lorx.hallelx2.com"
CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/lorx"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/lorx"
LOG_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/lorx"
CONFIG="$CONFIG_DIR/lorx.toml"
LISTEN="127.0.0.1:4040"

mkdir -p "$CONFIG_DIR" "$DATA_DIR" "$LOG_DIR"
chmod 700 "$CONFIG_DIR"

if [[ ! -f "$CONFIG" ]]; then
  cat > "$CONFIG" <<TOML
# Written by deploy/laptop/lorx-up.sh. Edit freely; the script does not overwrite it.
listen = "$LISTEN"
data_dir = "$DATA_DIR"
# Where people and git reach this server: the relay's fixed address.
public_url = "$RELAY_URL"
web_url = "$WEB_URL"

[auth]
# Requests arrive as client -> relay Worker -> quick tunnel -> cloudflared -> here. Measured
# 2026-09-24: X-Forwarded-For arrives as "<client>, <Cloudflare egress>" from 127.0.0.1, so the
# client is two hops back. See docs/DEPLOY.md.
proxy_hops = 2

[mail]
# Codes and links are written to the log until a mail provider is configured:
#   provider = "resend"; resend_api_key = "..."; from = "Lorx <no-reply@...>"
provider = "log"
TOML
  chmod 600 "$CONFIG"
  echo "wrote $CONFIG"
fi

echo "building lorx (release)..."
cargo build --quiet --release -p lorx-server --bin lorx --manifest-path "$REPO/Cargo.toml"
LORX="$REPO/target/release/lorx"

pids=()
cleanup() {
  echo
  echo "stopping..."
  # The relay stops forwarding at once rather than timing out against a dead tunnel.
  (cd "$REPO/deploy/relay" && npx -y wrangler@latest kv key delete --binding RELAY --remote origin >/dev/null 2>&1) || true
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
  wait 2>/dev/null || true
}
trap cleanup EXIT INT TERM

"$LORX" serve --config "$CONFIG" >>"$LOG_DIR/lorx.log" 2>&1 &
pids+=($!)
for i in $(seq 1 60); do
  curl -fsS "http://$LISTEN/api/v1/health" >/dev/null 2>&1 && break
  if ! kill -0 "${pids[0]}" 2>/dev/null; then
    echo "lorx serve exited; see $LOG_DIR/lorx.log" >&2
    tail -20 "$LOG_DIR/lorx.log" >&2
    exit 1
  fi
  sleep 0.5
done
echo "lorx serve is up on $LISTEN (log: $LOG_DIR/lorx.log)"

: > "$LOG_DIR/tunnel.log"
cloudflared tunnel --no-autoupdate --url "http://$LISTEN" >>"$LOG_DIR/tunnel.log" 2>&1 &
pids+=($!)
TUNNEL=""
for i in $(seq 1 60); do
  TUNNEL="$(grep -o 'https://[a-z0-9-]*\.trycloudflare\.com' "$LOG_DIR/tunnel.log" | head -1 || true)"
  [[ -n "$TUNNEL" ]] && break
  sleep 1
done
[[ -n "$TUNNEL" ]] || { echo "the tunnel did not start; see $LOG_DIR/tunnel.log" >&2; exit 1; }

# A new quick tunnel takes a few seconds to answer.
for i in $(seq 1 60); do
  curl -fsS "$TUNNEL/api/v1/health" >/dev/null 2>&1 && break
  sleep 1
done

(cd "$REPO/deploy/relay" && npx -y wrangler@latest kv key put --binding RELAY --remote origin "$TUNNEL" >/dev/null)
# The relay caches the address for 10 seconds.
for i in $(seq 1 30); do
  curl -fsS "$RELAY_URL/api/v1/health" >/dev/null 2>&1 && break
  sleep 1
done

echo
echo "Lorx is up:"
echo "  web      $WEB_URL"
echo "  api/git  $RELAY_URL"
echo "  logs     $LOG_DIR/lorx.log   (sign-up codes are here until mail is configured)"
echo "Ctrl-C to stop."
wait "${pids[0]}"
