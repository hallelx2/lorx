#!/usr/bin/env bash
# Pull the latest mobile design from the OpenDesign project into design-source/, and the
# avatars the app bundles into assets/people. Then regenerate tokens and icons (bun run sync).
set -euo pipefail
SRC="${LORX_DESIGN_SRC:-$HOME/dev/tools/open-design/.od/projects/83a10b67-0c85-4097-af6d-0cdc1e22cf47/lorx}"
DST="$(cd "$(dirname "$0")/.." && pwd)"
[ -d "$SRC/mobile" ] || { echo "no mobile design at $SRC (set LORX_DESIGN_SRC)" >&2; exit 1; }
rsync -a --delete --exclude '*.artifact.json' "$SRC/mobile/" "$DST/design-source/mobile/"
rsync -a --delete "$SRC/fonts/" "$DST/design-source/fonts/"
rsync -a --delete "$SRC/assets/people/" "$DST/design-source/assets/people/"
rsync -a "$SRC/assets/people/" "$DST/assets/people/"
cat > "$DST/design-source/SOURCE.md" <<MD
Vendored from OpenDesign project 83a10b67-0c85-4097-af6d-0cdc1e22cf47 (lorx/mobile, fonts, assets/people) on $(date -Iseconds).
Re-sync with: bun run sync
MD
echo "synced from $SRC"
