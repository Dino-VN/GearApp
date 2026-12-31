#!/usr/bin/env bash
# Installs an AppImage into a home of its own, draws the demo with it, updates it and removes it again:
#   bash packaging/linux/smoke.sh dist/GearApp-linux-x64.AppImage shots
set -euo pipefail
IMAGE="$(realpath "${1:?the AppImage}")"; SHOTS="${2:?folder for the picture}"
mkdir -p "$SHOTS"; SHOTS="$(realpath "$SHOTS")"
chmod +x "$IMAGE"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
fail() { echo "smoke: $*" >&2; exit 1; }
# With signs in its name that an entry of the menu has to mark, and another lock than a GearApp that runs here.
export HOME="$WORK/a \$home" TMPDIR="$WORK/tmp" APPIMAGE_EXTRACT_AND_RUN=1 GEARAPP_TRY_REPORTS=off GEARAPP_FORCE_DEMO=1
unset XDG_DATA_HOME XDG_CONFIG_HOME
mkdir -p "$HOME" "$TMPDIR"
app="$HOME/.local/share/gearapp/app"

"$IMAGE" --portable --probe || fail "does not start"
[ ! -e "$HOME/.local/share/gearapp" ] || fail "installed without being asked to"
"$IMAGE" --install >/dev/null
# With the same version there, the AppImage starts the installed program and asks nothing.
timeout 60 "$IMAGE" --demo --headless-render "$SHOTS/linux.png" --frames 2
[ -s "$SHOTS/linux.png" ] || fail "nothing was drawn"
[ -x "$app/gearapp" ] || fail "not installed"
[ "$(readlink "$HOME/.local/bin/gearapp")" = "$app/gearapp" ] || fail "no command"
[ -s "$HOME/.local/share/icons/hicolor/256x256/apps/gearapp.png" ] || fail "no icon"
grep -qF 'a \\$home/.local/share/gearapp/app/gearapp"' "$HOME/.local/share/applications/gearapp.desktop" || fail "the entry of the menu does not lead to the app"
if command -v desktop-file-validate >/dev/null; then desktop-file-validate "$HOME/.local/share/applications/gearapp.desktop" || fail "the entry of the menu is not valid"; fi

version="$(cat "$app/version")"
echo 0.0.1 >"$app/version"
[ "$("$IMAGE" --install)" = "$app/gearapp" ] || fail "the updater does not learn where the program is"
[ "$(cat "$app/version")" = "$version" ] || fail "not updated"
"$app/gearapp" --probe || fail "the updated program does not start"
[ "$(ls "$HOME/.local/share/gearapp")" = app ] || fail "something is left behind"

# What the scripts of a desktop use.
for file in bar.sh noctalia/gearapp/plugin.toml plasma/*/metadata.json gnome/*/extension.js cinnamon/*/applet.js; do
  [ -s "$(echo "$app"/desktop/$file)" ] || fail "no $file"
done
if "$app/gearapp" --status >"$WORK/status"; then fail "a status without the app"; fi
grep -q '"running":false' "$WORK/status" || fail "no status"
if "$app/gearapp" --dpi next 2>/dev/null; then fail "a DPI without the app"; fi

"$app/setup" --uninstall
[ ! -e "$HOME/.local/share/gearapp" ] && [ ! -L "$HOME/.local/bin/gearapp" ] || fail "not removed"
echo "smoke: ok, version $version"
