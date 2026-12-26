#!/bin/sh
# Installs bit (if needed), registers this machine as a Lorx runner, and optionally starts it
# as a user-level background service.
#
#   curl -fsSL https://lorx.space/install-runner.sh | sh -s -- --token lorx_rr_…
#   curl -fsSL https://lorx.space/install-runner.sh | sh -s -- --token lorx_rr_… --service
#   curl -fsSL https://lorx.space/install-runner.sh | sh -s -- --token lorx_rr_… --name ci-1 --labels gpu --service
#
# Options: --token <token>, --server <url>, --name <name>, --labels <labels>, --service,
#          --version <version>, --to <directory>.
# Environment:
#   LORX_RUNNER_TOKEN  the one-time registration token, if --token is not given
#   LORX_HOST          the Lorx host (default: https://git.lorx.space)
#   BIT_VERSION        a bit version to install (default: the latest)
#   BIT_INSTALL_DIR    where to put bit (default: $HOME/.local/bin)
#   BIT_DOWNLOAD_URL   where bit releases live (default: https://git.lorx.space/dl/bit)
#   LORX_INSTALL_URL   where to fetch install.sh (default: https://lorx.space/install.sh)
#
# Linux and macOS. Nothing runs as root. Everything is inside main(), so a download cut short
# runs nothing.

set -eu

main() {
  token="${LORX_RUNNER_TOKEN:-}"
  server="${LORX_HOST:-}"
  name=""
  labels=""
  service=0
  version="${BIT_VERSION:-}"
  dir="${BIT_INSTALL_DIR:-}"

  while [ $# -gt 0 ]; do
    case "$1" in
      --token) [ $# -ge 2 ] || fail "--token needs a registration token"; token="$2"; shift 2 ;;
      --token=*) token="${1#*=}"; shift ;;
      --server) [ $# -ge 2 ] || fail "--server needs a URL"; server="$2"; shift 2 ;;
      --server=*) server="${1#*=}"; shift ;;
      --name) [ $# -ge 2 ] || fail "--name needs a name"; name="$2"; shift 2 ;;
      --name=*) name="${1#*=}"; shift ;;
      --labels) [ $# -ge 2 ] || fail "--labels needs a comma-separated list"; labels="$2"; shift 2 ;;
      --labels=*) labels="${1#*=}"; shift ;;
      --service) service=1; shift ;;
      --version) [ $# -ge 2 ] || fail "--version needs a version"; version="$2"; shift 2 ;;
      --version=*) version="${1#*=}"; shift ;;
      --to) [ $# -ge 2 ] || fail "--to needs a directory"; dir="$2"; shift 2 ;;
      --to=*) dir="${1#*=}"; shift ;;
      -h | --help)
        say "usage: install-runner.sh --token lorx_rr_… [--server <url>] [--name <name>] [--labels <labels>] [--service]"
        say "       install-runner.sh --help"
        exit 0
        ;;
      *) fail "unknown option $1 (try --help)" ;;
    esac
  done

  [ -n "$token" ] || fail "a registration token is required: pass --token lorx_rr_… (make one in Settings → Runners)"

  need uname
  detect_os_arch >/dev/null

  if [ -z "$dir" ]; then
    dir="${BIT_INSTALL_DIR:-$HOME/.local/bin}"
  fi
  # `--to=~/bin` reaches here unexpanded. (The quoted ~ is meant literally.)
  # shellcheck disable=SC2088
  case "$dir" in
    "~") dir="$HOME" ;;
    "~/"*) dir="$HOME/${dir#"~/"}" ;;
    /*) ;;
    *) dir="$(pwd)/$dir" ;;
  esac

  bit="$(find_bit "$dir")"
  if [ -n "$bit" ] && "$bit" runner install --help >/dev/null 2>&1 && [ -z "$version" ]; then
    say "Using bit already installed at $bit"
  else
    if [ -n "$bit" ] && [ -z "$version" ]; then
      say "The bit at $bit is too old for one-step runner install; updating it"
    fi
    install_bit "$dir" "$version"
    bit="$dir/bit"
    [ -x "$bit" ] || fail "bit was not installed at $bit"
  fi

  if ! command -v git >/dev/null 2>&1; then
    say "git isn't installed. The runner needs it to fetch job checkouts:"
    say "  $(git_hint)"
  fi

  set -- runner install --token "$token"
  if [ -n "$server" ]; then
    set -- "$@" --server "$server"
  fi
  if [ -n "$name" ]; then
    set -- "$@" --name "$name"
  fi
  if [ -n "$labels" ]; then
    set -- "$@" --labels "$labels"
  fi
  if [ "$service" -eq 1 ]; then
    set -- "$@" --service
  fi

  say "Registering this machine as a Lorx runner"
  "$bit" "$@" || fail "registration failed"

  say ""
  if [ "$service" -eq 1 ]; then
    say "The runner is registered and the background service is set up."
    say "Check it with: $bit runner status"
    say "Remove it later with: $bit runner unregister"
  else
    say "The runner is registered."
    say "Start it with: $bit runner run"
    say "Or keep it running in the background: $bit runner install --token <new token> --service"
    say "Check it with: $bit runner status"
  fi
}

detect_os_arch() {
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$arch" in
    x86_64 | amd64 | aarch64 | arm64) ;;
    *) fail "no bit build for $arch yet: build it from source with cargo install --locked --path crates/bit in a checkout of Lorx" ;;
  esac
  case "$os" in
    Linux | Darwin) echo "$os $arch" ;;
    MINGW* | MSYS* | CYGWIN*)
      fail "on Windows, install bit with: irm https://lorx.space/install.ps1 | iex"
      ;;
    *) fail "no bit build for $os yet: build it from source with cargo install --locked --path crates/bit in a checkout of Lorx" ;;
  esac
}

find_bit() {
  dir="$1"
  if [ -x "$dir/bit" ]; then
    echo "$dir/bit"
    return
  fi
  if command -v bit >/dev/null 2>&1; then
    command -v bit
    return
  fi
  echo ""
}

install_bit() {
  dir="$1"
  version="$2"
  installer="${LORX_INSTALL_URL:-https://lorx.space/install.sh}"
  proto='=https'
  case "$installer" in
    https://*) ;;
    http://*) proto='=http,https' ;;
    *) fail "LORX_INSTALL_URL must be an http(s) URL" ;;
  esac
  tmp="$(mktemp -d 2>/dev/null || mktemp -d -t lorx-runner)"
  trap 'rm -rf "$tmp"' EXIT INT TERM
  say "Installing bit"
  fetch "$installer" "$tmp/install.sh" || fail "could not download $installer"
  # Pass through version and install directory the same way install.sh expects.
  set --
  if [ -n "$version" ]; then
    set -- "$@" --version "$version"
  fi
  set -- "$@" --to "$dir"
  BIT_INSTALL_DIR="$dir" BIT_VERSION="${version:-${BIT_VERSION:-}}" sh "$tmp/install.sh" "$@" \
    || fail "could not install bit"
}

fetch() {
  if command -v curl >/dev/null 2>&1; then
    curl --proto "$proto" --proto-redir "$proto" --tlsv1.2 -fsSL --retry 3 -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    if wget_https; then wget --https-only -q -O "$2" "$1"; else wget -q -O "$2" "$1"; fi
  else
    fail "install needs curl or wget"
  fi
}

wget_https() {
  [ "$proto" = '=https' ] && wget --help 2>&1 | grep -q -- '--https-only'
}

git_hint() {
  case "$(uname -s)" in
    Darwin) echo "xcode-select --install   (or: brew install git)"; return ;;
  esac
  # shellcheck disable=SC1091
  ids="$( . /etc/os-release 2>/dev/null; echo "${ID:-} ${ID_LIKE:-}" )"
  case " $ids " in
    *" alpine "*) echo "sudo apk add git" ;;
    *" arch "*) echo "sudo pacman -S git" ;;
    *" fedora "*|*" rhel "*|*" centos "*) echo "sudo dnf install git" ;;
    *" opensuse "*|*" suse "*) echo "sudo zypper install git" ;;
    *" debian "*|*" ubuntu "*) echo "sudo apt install git" ;;
    *) echo "install git with your system's package manager (https://git-scm.com/downloads)" ;;
  esac
}

need() {
  command -v "$1" >/dev/null 2>&1 || fail "install needs $1"
}

say() {
  printf '%s\n' "$1"
}

fail() {
  printf 'lorx runner install: %s\n' "$1" >&2
  exit 1
}

main "$@"
