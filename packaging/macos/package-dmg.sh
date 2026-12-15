#!/usr/bin/env bash
set -euo pipefail

BIN_PATH="${1:?Usage: package-dmg.sh <binary_path> <version> <arch_label> <out_dir>}"
VERSION="${2:?Missing version}"
ARCH_LABEL="${3:?Missing arch_label}"
OUT_DIR="${4:-dist}"

mkdir -p "$OUT_DIR"

STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "$STAGE_DIR"' EXIT

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
ICON_ICNS="$REPO_ROOT/assets/icons/GearApp.icns"

APP_DIR="$STAGE_DIR/GearApp.app"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

cp "$BIN_PATH" "$APP_DIR/Contents/MacOS/gearapp"
chmod +x "$APP_DIR/Contents/MacOS/gearapp"
if [ -f "$ICON_ICNS" ]; then
  cp "$ICON_ICNS" "$APP_DIR/Contents/Resources/GearApp.icns"
fi

cat > "$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>GearApp</string>
    <key>CFBundleDisplayName</key>
    <string>GearApp</string>
    <key>CFBundleIdentifier</key>
    <string>com.dino.gearapp</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleExecutable</key>
    <string>gearapp</string>
    <key>CFBundleIconFile</key>
    <string>GearApp</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSUserNotificationAlertStyle</key>
    <string>alert</string>
</dict>
</plist>
EOF

# Ad-hoc sign so macOS Gatekeeper / Input Monitoring recognizes a stable bundle identity.
codesign --force --deep --sign - "$APP_DIR" || true

# 1. Auto-update tar.gz archive containing the binary.
tar -C "$APP_DIR/Contents/MacOS" -czf "$OUT_DIR/GearApp-macos-${ARCH_LABEL}.tar.gz" gearapp

# 2. Drag-and-drop macOS .dmg installer.
DMG_ROOT="$STAGE_DIR/dmg"
mkdir -p "$DMG_ROOT"
cp -R "$APP_DIR" "$DMG_ROOT/GearApp.app"
ln -s /Applications "$DMG_ROOT/Applications"

DMG_OUT="$OUT_DIR/GearApp-${VERSION}-macos-${ARCH_LABEL}.dmg"
rm -f "$DMG_OUT"
hdiutil create \
  -volname "GearApp ${VERSION}" \
  -srcfolder "$DMG_ROOT" \
  -ov \
  -format UDZO \
  "$DMG_OUT"

echo "Built macOS artifacts:"
ls -lh "$OUT_DIR/GearApp-macos-${ARCH_LABEL}.tar.gz" "$DMG_OUT"
