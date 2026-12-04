#!/bin/sh
# Prints SOURCE.txt for a bit release archive: AGPL-3.0 section 6(d) lets the corresponding
# source live on another server, as long as clear directions to it sit next to the binary.
# Usage: bit-source-notice.sh <version>
set -eu
[ $# -eq 1 ] || { echo "usage: $0 <version>" >&2; exit 2; }
cat <<NOTICE
bit $1 is free software under the GNU Affero General Public License v3.0 only (see LICENSE).

Its complete corresponding source is the tag bit-v$1 of the lorx repository:
  https://github.com/hallelx2/lorx/tree/bit-v$1
  git clone --branch bit-v$1 https://github.com/hallelx2/lorx

If you run a modified version as a network service, you must offer its users your source too.
NOTICE
