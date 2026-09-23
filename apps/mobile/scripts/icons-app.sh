#!/usr/bin/env bash
# App icon, Android adaptive layers and splash icon, all from the brand mark
# (apps/site/public/press/lorx-mark.svg: "an L drawn as a commit graph inside an open ring").
set -euo pipefail
cd "$(dirname "$0")/.."
MARK=../site/public/press/lorx-mark.svg
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
GREEN="#1f8a5b"
BG="#ffffff"
mono() { sed "s/$GREEN/$1/g" "$MARK" > "$T/$2.svg"; }
mono "$GREEN" green; mono "#ffffff" white; mono "#000000" black

# iOS / fallback icon: 1024, opaque, the mark at 62% on white
rsvg-convert -w 636 -h 636 "$T/green.svg" -o "$T/m.png"
magick -size 1024x1024 "xc:$BG" "$T/m.png" -gravity center -composite -alpha off assets/icon.png

# Android adaptive: 432px layers; the 66% safe zone is 288px, the mark sits at 240px inside it
rsvg-convert -w 240 -h 240 "$T/green.svg" -o "$T/f.png"
magick -size 432x432 xc:none "$T/f.png" -gravity center -composite assets/android-icon-foreground.png
magick -size 432x432 "xc:$BG" assets/android-icon-background.png
rsvg-convert -w 240 -h 240 "$T/black.svg" -o "$T/k.png"
magick -size 432x432 xc:none "$T/k.png" -gravity center -composite assets/android-icon-monochrome.png

# splash: the mark alone, transparent, drawn at imageWidth by expo-splash-screen
rsvg-convert -w 512 -h 512 "$T/green.svg" -o assets/splash-icon.png
rsvg-convert -w 48 -h 48 "$T/green.svg" -o assets/favicon.png
echo "icons written"
