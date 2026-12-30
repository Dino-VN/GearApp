#!/usr/bin/env bash
# Starts the packaged app twice with an empty home folder, in demo mode and as on a first start, clicks a
# few things and takes pictures. For the CI: it fails when the app does not start or ends by itself.
# Usage: smoke.sh <dmg> <out_dir>
set -uo pipefail
# It installs, ends and removes a GearApp and writes its settings, so never where somebody uses one.
if [ -e /Applications/GearApp.app ] || [ -e "$HOME/Library/Application Support/GearApp" ] || pgrep -x gearapp >/dev/null; then echo "smoke: there is a GearApp on this Mac"; exit 1; fi
DMG="${1:?dmg}"
OUT="${2:?out dir}"
mkdir -p "$OUT"
export GEARAPP_TRY_REPORTS=off
WORK="$(mktemp -d)"
hdiutil attach -nobrowse -readonly -mountpoint "$WORK/dmg" "$DMG" >/dev/null || exit 1
cp -R "$WORK/dmg/GearApp.app" "$WORK/"
# Started from the .dmg itself, where nothing can be written, an update has to find another folder.
"$WORK/dmg/GearApp.app/Contents/MacOS/gearapp" --check >"$OUT/from-dmg.txt"
grep -E "Runs from|Update to" "$OUT/from-dmg.txt"
hdiutil detach "$WORK/dmg" >/dev/null
codesign --verify --deep "$WORK/GearApp.app" || echo "smoke: the signature does not verify"
file "$WORK/GearApp.app/Contents/MacOS/gearapp"
clang -O1 -framework ApplicationServices "$(dirname "$0")/click.c" -o "$WORK/click" || exit 1
FAILED=0
grep -q "Update to .*: possible" "$OUT/from-dmg.txt" || { echo "update: no place for it"; FAILED=1; }

# A downloaded app that was never moved: macOS may run it from a read-only place. Only shown, as not every
# version of macOS lets a machine without a user open it.
mkdir -p "$WORK/downloads"
cp -R "$WORK/GearApp.app" "$WORK/downloads/"
xattr -w com.apple.quarantine "00c1;$(printf %x "$(date +%s)");Safari;" "$WORK/downloads/GearApp.app"
rm -f /tmp/gearapp-check.txt
open -n -W "$WORK/downloads/GearApp.app" --args --check & sleep 12
echo "downloaded:"; grep -E "Runs from|Update to" /tmp/gearapp-check.txt
mount | grep -i translocation
pkill -x CoreServicesUIAgent

try() { # name, seconds, demo or empty, clicks
  local home="$WORK/home-$1" log="$OUT/$1.log" args=()
  mkdir -p "$home"
  [ -n "$3" ] && args=(--demo) && export GEARAPP_FORCE_DEMO=1
  (cd / && HOME="$home" exec "$WORK/GearApp.app/Contents/MacOS/gearapp" ${args[@]+"${args[@]}"}) >"$log" 2>&1 &
  local pid=$!
  sleep "$2"
  screencapture -x "$OUT/$1.png" || echo "smoke: no picture"
  # Behind another window the three buttons lose their colour, but have to stay.
  if [ -n "$3" ]; then
    open -a Finder
    sleep 2
    screencapture -x "$OUT/$1-behind.png"
    "$WORK/click" "$pid" 400 27 >/dev/null
    sleep 1
  fi
  # What to click, from the upper left corner of the window; "item" is the one in the menu bar.
  local n=0 at
  for at in "${@:4}"; do
    n=$((n + 1))
    # shellcheck disable=SC2086
    "$WORK/click" "$pid" $at || echo "smoke: could not click $at"
    sleep 2
    screencapture -x "$OUT/$1-$n.png"
  done
  # The panel opening and closing, and hiding a device in it, as a film.
  if [ -n "$3" ]; then
    screencapture -x -v -V 11 "$OUT/$1.mov" &
    local film=$!
    sleep 3
    for at in item item item "panel 116 33" "panel 116 33" "panel 196 313"; do
      # shellcheck disable=SC2086
      "$WORK/click" "$pid" $at >/dev/null || echo "smoke: could not click $at"
      sleep 1
    done
    screencapture -x "$OUT/$1-hidden.png"
    wait "$film" || echo "smoke: no film"
  fi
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

# What an update asks of the new version before it replaces the old one.
"$WORK/GearApp.app/Contents/MacOS/gearapp" --probe || { echo "probe: ended with $?"; FAILED=1; }

bash "$(dirname "$0")/../../scripts/test-crash.sh" "$WORK/GearApp.app/Contents/MacOS/gearapp" || FAILED=1

# What a tester is asked to run: it has to end by itself and leave its answer.
rm -f /tmp/gearapp-check.txt
open -n -W "$WORK/GearApp.app" --args --check & sleep 15
cat /tmp/gearapp-check.txt || { echo "check: no answer"; FAILED=1; }
cp /tmp/gearapp-check.txt "$OUT/" 2>/dev/null

# The gear, the item in the menu bar twice, the red button, which leaves only that item, and "Open GearApp" in its panel.
try demo 12 yes "966 27" item item "23 27" item "69 467"
# The panel opening and closing ten times slower: the machines of the CI draw too few pictures a second to see it otherwise.
slow() {
  local pid film
  mkdir -p "$WORK/home-slow"
  (cd / && HOME="$WORK/home-slow" GEARAPP_FORCE_DEMO=1 GEARAPP_SLOW=10 exec "$WORK/GearApp.app/Contents/MacOS/gearapp" --demo) >"$OUT/slow.log" 2>&1 &
  pid=$!
  sleep 9
  screencapture -x -v -V 13 "$OUT/slow.mov" &
  film=$!
  sleep 3
  "$WORK/click" "$pid" item >/dev/null || echo "smoke: could not click item"
  sleep 5
  "$WORK/click" "$pid" item >/dev/null || echo "smoke: could not click item"
  wait "$film" || echo "smoke: no film"
  kill "$pid"
  wait "$pid" 2>/dev/null
}
slow
# The start of the setup.
try first-start 10 "" "125 402"

# The first start keeps that it was shown: started like above, and by the system as from the Dock.
kept() { # name, home
  local dir="$2/Library/Application Support/GearApp"
  echo "$1:"
  ls -laeO@ "$dir"
  if [ ! -s "$dir/settings.json" ] || [ ! -e "$dir/setup-done" ]; then
    echo "$1: the settings were not saved"
    FAILED=1
  fi
}
kept first-start "$WORK/home-first-start"
sudo fs_usage -w -t 14 -f pathname 2>&1 | grep -i gearapp >"$OUT/files.txt" &
sleep 2
open -n "$WORK/GearApp.app"
sleep 8
screencapture -x "$OUT/from-dock.png"
pkill -x gearapp
sleep 5
kept from-dock "$HOME"
grep -E 'Application Support/GearApp' "$OUT/files.txt" | head -60

# Started from the .dmg it offers to install itself, and after Return it runs from Applications.
hdiutil attach -nobrowse -readonly -mountpoint "$WORK/dmg" "$DMG" >/dev/null || exit 1
(cd / && exec "$WORK/dmg/GearApp.app/Contents/MacOS/gearapp") >"$OUT/offer.log" 2>&1 &
sleep 6
screencapture -x "$OUT/offer.png"
osascript -e 'tell application "System Events" to key code 36'
sleep 12
screencapture -x "$OUT/offer-done.png"
if pgrep -f "^/Applications/GearApp.app/Contents/MacOS/gearapp" >/dev/null; then
  echo "offer: installed and restarted"
else
  echo "offer: does not run from Applications"
  ps ax | grep -i "gearapp\|osascript" | grep -v grep
  FAILED=1
fi
codesign --verify --deep /Applications/GearApp.app || FAILED=1
pkill -x gearapp; pkill -x osascript
hdiutil detach -force "$WORK/dmg" >/dev/null
cp "$HOME"/Library/Logs/DiagnosticReports/gearapp*.ips "$OUT/" 2>/dev/null
rm -rf "$WORK" /Applications/GearApp.app "$HOME/Library/Application Support/GearApp"
exit "$FAILED"
