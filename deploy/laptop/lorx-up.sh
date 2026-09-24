#!/usr/bin/env bash
# Runs the Lorx backend on this machine and puts it on the internet at the lorx-relay address
# (HAL-1527): temporary hosting until Lorx has a server of its own.
#
#   deploy/laptop/lorx-up.sh            # build, start, publish; Ctrl-C stops everything
#
# What it does:
#   1. builds `lorx` (release) and writes ~/.config/lorx/lorx.toml the first time;
#   2. starts `lorx serve` on 127.0.0.1:4040, data in ~/.local/share/lorx;
#   3. opens a Cloudflare quick tunnel to it and publishes the tunnel's address to the relay's
#      KV, refreshing it every 5 minutes, and every 30 s after a failed one (the relay
#      stops using an address not refreshed for 15), so https://lorx-relay.halleluyaholudele.workers.dev and lorx.hallelx2.com's API
#      reach this machine;
#   4. stops when either process dies, and on exit stops both and withdraws the address.
#
# Every wait fails loudly: the script never says "up" unless it checked.
# Needs: cargo, git 2.45+, cloudflared, npx; wrangler logged in to the Cloudflare account.
set -euo pipefail
umask 077

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
RELAY_URL="https://lorx-relay.halleluyaholudele.workers.dev"
WEB_URL="https://lorx.hallelx2.com"
WRANGLER=(npx -y wrangler@4.137.0)
CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/lorx"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/lorx"
LOG_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/lorx"
CONFIG="$CONFIG_DIR/lorx.toml"
LISTEN="127.0.0.1:4040"

fail() {
  echo "error: $*" >&2
  exit 1
}

mkdir -p "$CONFIG_DIR" "$DATA_DIR" "$LOG_DIR"
# Logs carry sign-up codes and reset links while mail goes to the log: this user only.
chmod 700 "$CONFIG_DIR" "$LOG_DIR"
chmod 600 "$LOG_DIR"/*.log 2>/dev/null || true

command -v cloudflared >/dev/null || fail "cloudflared is not installed"
# A real call, not `whoami`: that only reads the saved token, which may have expired.
(cd "$REPO/deploy/relay" && "${WRANGLER[@]}" kv key list --binding RELAY --remote >/dev/null 2>&1) \
  || fail "wrangler cannot reach Cloudflare (login expired?): run 'npx wrangler@4.137.0 login' first"
if curl -fsS -m 2 "http://$LISTEN/api/v1/health" >/dev/null 2>&1; then
  fail "something is already answering on $LISTEN (another lorx serve?); stop it first"
fi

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
  echo "wrote $CONFIG"
fi

echo "building lorx (release)..."
cargo build --quiet --release -p lorx-server --bin lorx --manifest-path "$REPO/Cargo.toml"
LORX="$REPO/target/release/lorx"

publish() { # url: writes { url, published_at } for the relay
  local value
  value="$(printf '{"url":"%s","published_at":%s}' "$1" "$(($(date +%s) * 1000))")"
  # Bounded: a network blip can leave wrangler hanging on a half-open connection, and a hung
  # refresh must count as a failed one.
  (cd "$REPO/deploy/relay" && timeout 60 "${WRANGLER[@]}" kv key put --binding RELAY --remote origin "$value" >/dev/null)
}

pids=()
cleaned=""
cleanup() {
  [[ -n "$cleaned" ]] && return
  cleaned=1
  echo
  echo "stopping..."
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
  # A refresh already under way finishes first (at most 60 s): one landing after the delete
  # below would put a dead tunnel's address back for 15 minutes.
  if [[ -n "${HEARTBEAT:-}" ]]; then wait "$HEARTBEAT" 2>/dev/null || true; fi
  # Withdraw the address, so the relay stops forwarding to a tunnel that is gone.
  if ! (cd "$REPO/deploy/relay" && timeout 60 "${WRANGLER[@]}" kv key delete --binding RELAY --remote origin >/dev/null 2>&1); then
    echo "warning: could not withdraw the relay's address; it expires on its own within 15 minutes" >&2
  fi
  wait 2>/dev/null || true
}
trap 'exit 130' INT TERM
trap cleanup EXIT

"$LORX" serve --config "$CONFIG" >>"$LOG_DIR/lorx.log" 2>&1 &
LORX_PID=$!
pids+=("$LORX_PID")
up=""
for _ in $(seq 1 120); do
  kill -0 "$LORX_PID" 2>/dev/null || { tail -20 "$LOG_DIR/lorx.log" >&2; fail "lorx serve exited; see $LOG_DIR/lorx.log"; }
  if curl -fsS -m 2 "http://$LISTEN/api/v1/health" >/dev/null 2>&1; then up=1; break; fi
  sleep 0.5
done
[[ -n "$up" ]] || fail "lorx serve did not answer on $LISTEN within 60 s; see $LOG_DIR/lorx.log"
echo "lorx serve is up on $LISTEN (log: $LOG_DIR/lorx.log)"

: > "$LOG_DIR/tunnel.log"
cloudflared tunnel --no-autoupdate --url "http://$LISTEN" >>"$LOG_DIR/tunnel.log" 2>&1 &
TUNNEL_PID=$!
pids+=("$TUNNEL_PID")
TUNNEL=""
for _ in $(seq 1 60); do
  kill -0 "$TUNNEL_PID" 2>/dev/null || fail "cloudflared exited; see $LOG_DIR/tunnel.log"
  # Only the address cloudflared announces as created, never one from an error message.
  TUNNEL="$(grep -A2 -i "quick tunnel has been created" "$LOG_DIR/tunnel.log" \
    | grep -o 'https://[a-z0-9-]*\.trycloudflare\.com' | grep -v '^https://api\.' | head -1 || true)"
  [[ -n "$TUNNEL" ]] && break
  sleep 1
done
[[ -n "$TUNNEL" ]] || fail "the tunnel did not start within 60 s; see $LOG_DIR/tunnel.log"

# A new quick tunnel takes a few seconds to answer; publish only one that reaches lorx. The
# name is looked up over DNS-over-HTTPS: an early lookup through this machine's resolver,
# before the name existed, would be cached as "no such name" and fail every retry.
up=""
for _ in $(seq 1 90); do
  if curl -fsS -m 5 --doh-url https://cloudflare-dns.com/dns-query "$TUNNEL/api/v1/health" >/dev/null 2>&1; then up=1; break; fi
  sleep 1
done
[[ -n "$up" ]] || fail "the tunnel $TUNNEL never reached lorx serve"

publish "$TUNNEL" || fail "could not publish the tunnel address to the relay"
# The relay sees a new address within about 40 s (KV edge cache plus its own).
up=""
for _ in $(seq 1 90); do
  if curl -fsS -m 5 "$RELAY_URL/api/v1/health" >/dev/null 2>&1; then up=1; break; fi
  sleep 1
done
[[ -n "$up" ]] || fail "the relay did not reach this machine within 90 s"

# Heartbeat: keeps the address fresh while both processes live. The relay drops an address 15
# minutes after its last refresh, so a failed refresh (a network blip, a lapsed wrangler login)
# is retried every 30 s rather than left for the next 5-minute beat: three misses in a row
# would otherwise take the API offline with the laptop and tunnel perfectly healthy.
# LORX_HEARTBEAT_SECS and LORX_HEARTBEAT_RETRY_SECS change the two intervals (for testing).
heartbeat() {
  local every="${LORX_HEARTBEAT_SECS:-300}" retry="${LORX_HEARTBEAT_RETRY_SECS:-30}"
  local stop="" nap="" last_ok wait_s age
  # Stopping: end the nap at once, but let a refresh under way finish (cleanup waits for it).
  trap 'stop=1; [[ -n "$nap" ]] && kill "$nap" 2>/dev/null' TERM
  last_ok=$(date +%s)
  wait_s="$every"
  while [[ -z "$stop" ]]; do
    sleep "$wait_s" &
    nap=$!
    wait "$nap" 2>/dev/null || true
    nap=""
    [[ -n "$stop" ]] && break
    if publish "$TUNNEL"; then
      if [[ "$wait_s" != "$every" ]]; then
        echo "relay address refreshed again after $(($(date +%s) - last_ok)) s" >&2
      fi
      last_ok=$(date +%s)
      wait_s="$every"
    else
      age=$(($(date +%s) - last_ok))
      if ((age >= 900)); then
        echo "error: the relay's address expired $((age - 900)) s ago, so $WEB_URL's API is offline. Retrying every ${retry} s; if this keeps failing, check the Cloudflare login: npx wrangler@4.137.0 login" >&2
      else
        echo "warning: could not refresh the relay's address (last refreshed ${age} s ago; the relay drops it at 900 s); retrying in ${retry} s" >&2
      fi
      wait_s="$retry"
    fi
  done
}
heartbeat &
HEARTBEAT=$!
pids+=("$HEARTBEAT")

echo
echo "Lorx is up:"
echo "  web      $WEB_URL"
echo "  api/git  $RELAY_URL"
echo "  logs     $LOG_DIR/lorx.log   (sign-up codes are here until mail is configured)"
echo "Ctrl-C to stop."

# Either process dying ends the run (and withdraws the address): a dead tunnel must not stay
# published.
set +e
wait -n "$LORX_PID" "$TUNNEL_PID"
status=$?
set -e
kill -0 "$LORX_PID" 2>/dev/null || echo "lorx serve stopped; see $LOG_DIR/lorx.log" >&2
kill -0 "$TUNNEL_PID" 2>/dev/null || echo "the tunnel stopped; see $LOG_DIR/tunnel.log" >&2
exit "$status"
