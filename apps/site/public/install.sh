#!/bin/sh
# Installs bit, the Lorx command line, on Linux and macOS.
#
#   curl -fsSL https://bit.lorx.space/install.sh | sh
#   curl -fsSL https://bit.lorx.space/install.sh | sh -s -- --version 0.1.0 --to ~/bin
#
# Options: --version <version>, --to <directory>. Or environment variables:
#   BIT_VERSION       a version to install, such as 0.1.0 (default: the latest)
#   BIT_INSTALL_DIR   where to put the binary (default: $HOME/.local/bin)
#   BIT_DOWNLOAD_URL  where releases live (default: https://git.lorx.space/dl/bit)
#
# It downloads the archive for this machine, checks it against the release's SHA256SUMS, and
# puts `bit` in BIT_INSTALL_DIR. Nothing runs as root and nothing outside that directory changes.
# Everything is inside main(), so a download cut short runs nothing.

set -eu

main() {
  while [ $# -gt 0 ]; do
    case "$1" in
      --version) [ $# -ge 2 ] || fail "--version needs a version"; BIT_VERSION="$2"; shift 2 ;;
      --version=*) BIT_VERSION="${1#*=}"; shift ;;
      --to) [ $# -ge 2 ] || fail "--to needs a directory"; BIT_INSTALL_DIR="$2"; shift 2 ;;
      --to=*) BIT_INSTALL_DIR="${1#*=}"; shift ;;
      -h | --help)
        say "usage: install.sh [--version <version>] [--to <directory>]"
        exit 0
        ;;
      *) fail "unknown option $1 (try --help)" ;;
    esac
  done
  base="${BIT_DOWNLOAD_URL:-https://git.lorx.space/dl/bit}"
  base="${base%/}"
  # https only, redirects included; plain http only for a mirror you name yourself (the
  # default is https).
  proto='=https'
  case "$base" in
    https://*) ;;
    http://*) proto='=http,https' ;;
    *) fail "BIT_DOWNLOAD_URL must be an http(s) URL" ;;
  esac
  dir="${BIT_INSTALL_DIR:-$HOME/.local/bin}"
  # `--to=~/bin` reaches here unexpanded, and a relative directory would make the PATH advice
  # wrong: always an absolute path. (The quoted ~ is meant literally.)
  # shellcheck disable=SC2088
  case "$dir" in
    "~") dir="$HOME" ;;
    "~/"*) dir="$HOME/${dir#"~/"}" ;;
    /*) ;;
    *) dir="$(pwd)/$dir" ;;
  esac

  need uname
  need tar
  need mkdir
  need mktemp

  target="$(detect_target)"

  version="${BIT_VERSION:-}"
  if [ -z "$version" ]; then
    version="$(fetch_text "$base/latest")" || fail "could not find the latest version at $base/latest"
  fi
  version="${version#v}"
  version="$(printf '%s' "$version" | tr -d '[:space:]')"
  case "$version" in
    '' | *[!0-9A-Za-z.+-]*) fail "\"$version\" is not a version" ;;
  esac

  archive="bit-$version-$target.tar.gz"
  url="$base/v$version/$archive"

  tmp="$(mktemp -d 2>/dev/null || mktemp -d -t bit)"
  trap 'rm -rf "$tmp"' EXIT INT TERM

  say "Downloading bit $version for $target"
  fetch "$url" "$tmp/$archive" || fail "could not download $url"
  fetch "$base/v$version/SHA256SUMS" "$tmp/SHA256SUMS" || fail "could not download the checksums for $version"
  verify "$tmp" "$archive"

  tar -xzf "$tmp/$archive" -C "$tmp" || fail "could not unpack $archive"
  [ -f "$tmp/bit" ] || fail "$archive has no bit in it"

  mkdir -p "$dir" || fail "could not create $dir (set BIT_INSTALL_DIR to somewhere you can write)"
  # Replace in one step, so a bit that is running keeps working and a failed copy leaves the
  # old one in place.
  cp "$tmp/bit" "$dir/.bit.new" || fail "could not write to $dir"
  chmod 755 "$dir/.bit.new"
  mv -f "$dir/.bit.new" "$dir/bit"

  say "Installed $("$dir/bit" --version 2>/dev/null || echo "bit $version") to $dir/bit"

  case ":${PATH:-}:" in
    *":$dir:"*) ;;
    *)
      say ""
      say "$dir is not on your PATH. Add it, for example:"
      case "${SHELL:-}" in
        */fish) say "  fish_add_path $dir" ;;
        */zsh) say "  echo 'export PATH=\"$dir:\$PATH\"' >> ~/.zshrc && exec zsh" ;;
        *) say "  echo 'export PATH=\"$dir:\$PATH\"' >> ~/.bashrc && exec bash" ;;
      esac
      ;;
  esac
  say ""
  # bit runs on top of git: say so now, rather than on the first command.
  if command -v git >/dev/null 2>&1; then
    say "Next: bit setup   (checks git, your commit name and email, and signs you in)"
  else
    say ""
    say "bit needs git, and git isn't installed. Install it:"
    say "  $(git_hint)"
    say "Then: bit setup"
  fi
}

detect_target() {
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$arch" in
    x86_64 | amd64) arch=x86_64 ;;
    aarch64 | arm64) arch=aarch64 ;;
    *) fail "no bit build for $arch yet: build it from source with cargo install --locked --path crates/bit in a checkout of Lorx" ;;
  esac
  case "$os" in
    Linux)
      # Static (musl) builds: they run on any Linux, glibc or not.
      echo "$arch-unknown-linux-musl"
      ;;
    Darwin)
      # An x86_64 shell under Rosetta on Apple silicon still gets the native build.
      if [ "$arch" = x86_64 ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" = 1 ]; then
        arch=aarch64
      fi
      echo "$arch-apple-darwin"
      ;;
    MINGW* | MSYS* | CYGWIN*)
      fail "on Windows, run in PowerShell: irm https://bit.lorx.space/install.ps1 | iex"
      ;;
    *) fail "no bit build for $os yet: build it from source with cargo install --locked --path crates/bit in a checkout of Lorx" ;;
  esac
}

fetch() {
  if command -v curl >/dev/null 2>&1; then
    curl --proto "$proto" --tlsv1.2 -fsSL --retry 3 -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    if wget_https; then wget --https-only -q -O "$2" "$1"; else wget -q -O "$2" "$1"; fi
  else
    fail "install needs curl or wget"
  fi
}

fetch_text() {
  if command -v curl >/dev/null 2>&1; then
    curl --proto "$proto" --tlsv1.2 -fsSL --retry 3 "$1"
  elif command -v wget >/dev/null 2>&1; then
    if wget_https; then wget --https-only -q -O - "$1"; else wget -q -O - "$1"; fi
  else
    fail "install needs curl or wget"
  fi
}

# Whether to hold wget to https: always for an https source, if this wget can (BusyBox's, as on
# Alpine, has no --https-only; the URLs themselves are https either way).
wget_https() {
  [ "$proto" = '=https' ] && wget --help 2>&1 | grep -q -- '--https-only'
}

verify() {
  # `<hash>  <name>` (text mode) or `<hash> *<name>` (binary mode), the name matched whole.
  want="$(awk -v f="$2" 'length($1) == 64 && ($2 == f || $2 == "*" f) { print tolower($1); exit }' "$1/SHA256SUMS")"
  [ -n "$want" ] || fail "SHA256SUMS does not list $2"
  if command -v sha256sum >/dev/null 2>&1; then
    got="$(sha256sum "$1/$2" | cut -d' ' -f1)"
  elif command -v shasum >/dev/null 2>&1; then
    got="$(shasum -a 256 "$1/$2" | cut -d' ' -f1)"
  else
    fail "install needs sha256sum or shasum to check the download"
  fi
  [ "$want" = "$got" ] || fail "$2 does not match its checksum: not installing it"
}

# How to install git on this system, as one command.
git_hint() {
  case "$(uname -s)" in
    Darwin) echo "xcode-select --install   (or: brew install git)"; return ;;
  esac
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
  printf 'bit install: %s\n' "$1" >&2
  exit 1
}

main "$@"
