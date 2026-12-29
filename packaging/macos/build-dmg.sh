#!/usr/bin/env bash
# Builds dist/GearApp-<version>-macos-<arch>.dmg and the archive of the updater, on a Mac with Apple silicon.
# Blood has no compiler for Intel Macs, so x64 is a cross build. It needs full LTO: without it the
# object files fail with "unsupported relocation" (anomalyco/blood#179).
# Usage: build-dmg.sh <arm64|x64>
set -euo pipefail
LABEL="${1:?arm64 or x64}"
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
VERSION="$(sed -n 's/^ *version: "\([^"]*\)".*/\1/p' package.blood | head -1)"
grep -q "CURRENT_VERSION: str = \"$VERSION\"" src/app/updater.blood || { echo "package.blood and app/updater.blood disagree about the version" >&2; exit 1; }
case "$LABEL" in
  arm64) FLAGS=() ARCH=arm64 ;;
  x64) FLAGS=(--target x86_64-apple-darwin --lto full) ARCH=x86_64 ;;
  *) echo "build-dmg: arm64 or x64" >&2; exit 2 ;;
esac
OUT="dist/macos-$LABEL"
mkdir -p "$OUT"
[ -f "$OUT/libs/libsodium.a" ] || bash packaging/macos/libs.sh "$LABEL" "$OUT/libs"
export LIBRARY_PATH="$PWD/$OUT/libs"
# Blood builds for macOS 15 unless told otherwise, and takes nothing below 14.4: its runtime waits with
# os_sync_wait_on_address, which came with that version.
MACOSX_DEPLOYMENT_TARGET="$(cat packaging/macos/minimum-macos)"
export MACOSX_DEPLOYMENT_TARGET

trap 'rm -f native/common/vault_shares.inc' EXIT
if [ -n "${GEARAPP_MODEL_KEY:-}" ] || [ -f .gearapp-keys.env ]; then
  python3 scripts/vault-key.py
else
  echo "build-dmg: no GEARAPP_MODEL_KEY, the app will show no 3D models"
fi
blood build gearapp.main --release ${FLAGS[@]+"${FLAGS[@]}"} -o "$OUT/gearapp"
rm -f native/common/vault_shares.inc
lipo "$OUT/gearapp" -verify_arch "$ARCH"
vtool -show-build "$OUT/gearapp"
vtool -show-build "$OUT/gearapp" | grep -q "minos $MACOSX_DEPLOYMENT_TARGET\$" || { echo "build-dmg: not built for macOS $MACOSX_DEPLOYMENT_TARGET" >&2; exit 1; }
otool -L "$OUT/gearapp"
if otool -L "$OUT/gearapp" | tail -n +2 | grep -vE '^[[:space:]]+(/usr/lib/|/System/Library/)'; then
  echo "build-dmg: a library is not part of macOS" >&2
  exit 1
fi
bash packaging/macos/package-dmg.sh "$OUT/gearapp" "$VERSION" "$LABEL" dist
