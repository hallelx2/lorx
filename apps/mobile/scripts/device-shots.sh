#!/usr/bin/env bash
# Captures every ported screen from the Android emulator at the design's viewport
# (390x844 dp at 3x = 1170x2532), light and dark, into .verify/device/<name>-<theme>.png.
# Needs: the debug build installed, Metro on :8081.   scripts/device-shots.sh [name ...]
set -euo pipefail
cd "$(dirname "$0")/.."
DEV=${ANDROID_SERIAL:-emulator-5554}
A="adb -s $DEV"
OUT=.verify/device; mkdir -p "$OUT"
declare -A ROUTES=(
  [home]="lorx:///" [inbox]="lorx:///inbox" [search]="lorx:///search" [profile]="lorx:///profile"
  [user]="lorx:///user?u=women-44" [repo]="lorx:///repo" [list]="lorx:///list" [code]="lorx:///code"
  [cr]="lorx:///cr" [run]="lorx:///run" [issue-LX-123]="lorx:///issue?id=LX-123"
  [issue-LX-131]="lorx:///issue?id=LX-131" [issue-LX-127]="lorx:///issue?id=LX-127" [agent]="lorx:///agent"
)
names=("$@"); [ ${#names[@]} -eq 0 ] && names=("${!ROUTES[@]}")

$A shell wm size 1170x2532 >/dev/null
$A shell wm density 480 >/dev/null
$A reverse tcp:8081 tcp:8081 >/dev/null
# the dev client loads the bundle from Metro once; routes are deep links after that
$A shell am start -a android.intent.action.VIEW -d "exp+lorx://expo-development-client/?url=http%3A%2F%2F10.0.2.2%3A8081" >/dev/null
sleep "${BOOT_WAIT:-25}"
for theme in light dark; do
  [ "$theme" = dark ] && $A shell cmd uimode night yes >/dev/null || $A shell cmd uimode night no >/dev/null
  sleep 2
  for n in "${names[@]}"; do
    $A shell am start -a android.intent.action.VIEW -d "${ROUTES[$n]}" com.hallelx2.lorx >/dev/null
    sleep "${WAIT:-3}"
    $A exec-out screencap -p > "$OUT/$n-$theme.png"
    echo "$n-$theme"
  done
done
