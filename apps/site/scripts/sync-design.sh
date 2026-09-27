#!/usr/bin/env bash
# Pull the latest Lorx design handoff from the OpenDesign project into design-source/.
set -euo pipefail
SRC="${LORX_DESIGN_SRC:-$HOME/dev/tools/open-design/.od/projects/83a10b67-0c85-4097-af6d-0cdc1e22cf47/lorx}"
DST="$(cd "$(dirname "$0")/.." && pwd)"
# design-source/ can be ahead of the OpenDesign project: fixes made here (install commands,
# icons, mobile widths) that were never copied back. rsync --delete would throw them away without
# a word, so list what differs and stop unless told to overwrite it.
drift=$(diff -rq --exclude '*.artifact.json' "$SRC/site" "$DST/design-source/site" || true)
if [ -n "$drift" ] && [ "${SYNC_OVERWRITE:-}" != 1 ]; then
  echo "design-source/site differs from the OpenDesign project:" >&2
  echo "$drift" | sed 's/^/  /' >&2
  echo "Copy these fixes into the project first, or run with SYNC_OVERWRITE=1 to discard them." >&2
  exit 1
fi
rsync -a --delete --exclude '*.artifact.json' "$SRC/site/" "$DST/design-source/site/"
rsync -a "$SRC/brand-spec.md" "$SRC/index.html" "$SRC/app.html" "$SRC/dashboard-showcase.html" "$SRC/type-compare.html" "$DST/design-source/"
rsync -a --delete "$SRC/fonts/" "$DST/design-source/fonts/"
rsync -a --delete "$SRC/assets/" "$DST/design-source/assets/"
rsync -a "$SRC/fonts/" "$DST/public/fonts/"
rsync -a "$SRC/assets/people/" "$DST/public/assets/people/"
rsync -a "$SRC/site/press/" "$DST/public/press/"
cp "$SRC/brand-spec.md" "$DST/public/brand-spec.md"
# Design stylesheets are served untouched (see README): only the font paths change.
for css in lorx app; do
  sed "s#url('../../fonts/#url('/fonts/#g" "$DST/design-source/site/css/$css.css" > "$DST/public/css/$css.css"
done
echo "synced from $SRC"
