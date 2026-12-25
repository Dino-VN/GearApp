#!/usr/bin/env bash
# Starts the packaged app twice with an empty home folder, in demo mode and as on a first start, and takes
# pictures. For the CI: it fails when the app does not start or ends by itself.
# Usage: smoke.sh <dmg> <out_dir>
set -uo pipefail
DMG="${1:?dmg}"
OUT="${2:?out dir}"
mkdir -p "$OUT"
WORK="$(mktemp -d)"
hdiutil attach -nobrowse -readonly -mountpoint "$WORK/dmg" "$DMG" >/dev/null || exit 1
cp -R "$WORK/dmg/GearApp.app" "$WORK/"
hdiutil detach "$WORK/dmg" >/dev/null
codesign --verify --deep "$WORK/GearApp.app" || echo "smoke: the signature does not verify"
file "$WORK/GearApp.app/Contents/MacOS/gearapp"
FAILED=0

try() { # name, seconds, demo or empty
  local home="$WORK/home-$1" log="$OUT/$1.log" args=()
  mkdir -p "$home"
  [ -n "$3" ] && args=(--demo) && export GEARAPP_FORCE_DEMO=1
  (cd / && HOME="$home" exec "$WORK/GearApp.app/Contents/MacOS/gearapp" ${args[@]+"${args[@]}"}) >"$log" 2>&1 &
  local pid=$!
  sleep "$2"
  screencapture -x "$OUT/$1.png" || echo "smoke: no picture"
  if kill -0 "$pid" 2>/dev/null; then
    echo "$1: running, $(($(ps -o rss= -p "$pid") / 1024)) MB resident"
    footprint "$pid" 2>/dev/null | grep -m1 -i footprint
    kill "$pid"
    wait "$pid" 2>/dev/null
  else
    wait "$pid"
    echo "$1: ended by itself with $?"
    FAILED=1
  fi
  unset GEARAPP_FORCE_DEMO
  tail -20 "$log"
}

try demo 15 yes
try first-start 12 ""
cp "$HOME"/Library/Logs/DiagnosticReports/gearapp*.ips "$OUT/" 2>/dev/null
rm -rf "$WORK"
exit "$FAILED"
