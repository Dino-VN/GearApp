#!/usr/bin/env bash
set -euo pipefail

BIN_PATH="${1:?Usage: package-dmg.sh <binary_path> <version> <arch_label> <out_dir>}"
VERSION="${2:?Missing version}"
ARCH_LABEL="${3:?Missing arch_label}"
OUT_DIR="${4:-dist}"

mkdir -p "$OUT_DIR"

STAGE_DIR="$(mktemp -d)"
ATTACH_DEV=""
MOUNT_POINT=""
cleanup() {
  if [ -n "$ATTACH_DEV" ]; then
    hdiutil detach "$ATTACH_DEV" -quiet >/dev/null 2>&1 \
      || hdiutil detach "$ATTACH_DEV" -force -quiet >/dev/null 2>&1 || true
  elif [ -n "$MOUNT_POINT" ] && [ -d "$MOUNT_POINT" ]; then
    hdiutil detach "$MOUNT_POINT" -quiet >/dev/null 2>&1 \
      || hdiutil detach "$MOUNT_POINT" -force -quiet >/dev/null 2>&1 || true
  fi
  rm -rf "$STAGE_DIR"
}
trap cleanup EXIT

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
MINIMUM="$(cat "$SCRIPT_DIR/minimum-macos")"
ICON_BUNDLE="$REPO_ROOT/assets/icons/GearApp.icon"
ICON_ICNS="$REPO_ROOT/assets/icons/GearApp.icns"
ICON_CAR="$REPO_ROOT/assets/icons/Assets.car"
DMG_BACKGROUND="$SCRIPT_DIR/dmg-background.png"

APP_DIR="$STAGE_DIR/GearApp.app"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

cp "$BIN_PATH" "$APP_DIR/Contents/MacOS/gearapp"
chmod +x "$APP_DIR/Contents/MacOS/gearapp"

# Prefer compiling GearApp.icon with Xcode actool for macOS 26 Tahoe Liquid Glass & Tinted icons;
# fall back to the precompiled Assets.car + transparent GearApp.icns checked into assets/icons/.
if [ -d "$ICON_BUNDLE" ] && command -v xcrun >/dev/null 2>&1 && xcrun --find actool >/dev/null 2>&1; then
  ACTOOL_OUT="$STAGE_DIR/actool"
  mkdir -p "$ACTOOL_OUT"
  if xcrun actool "$ICON_BUNDLE" \
      --compile "$ACTOOL_OUT" \
      --output-format human-readable-text \
      --notices --warnings --errors \
      --output-partial-info-plist "$ACTOOL_OUT/icon-info.plist" \
      --app-icon GearApp \
      --include-all-app-icons \
      --enable-on-demand-resources NO \
      --development-region en \
      --target-device mac \
      --minimum-deployment-target "$MINIMUM" \
      --platform macosx >/dev/null 2>&1; then
    [ -f "$ACTOOL_OUT/Assets.car" ] && cp "$ACTOOL_OUT/Assets.car" "$APP_DIR/Contents/Resources/Assets.car"
    [ -f "$ACTOOL_OUT/GearApp.icns" ] && cp "$ACTOOL_OUT/GearApp.icns" "$APP_DIR/Contents/Resources/GearApp.icns"
  fi
fi

if [ ! -f "$APP_DIR/Contents/Resources/Assets.car" ] && [ -f "$ICON_CAR" ]; then
  cp "$ICON_CAR" "$APP_DIR/Contents/Resources/Assets.car"
fi
if [ ! -f "$APP_DIR/Contents/Resources/GearApp.icns" ] && [ -f "$ICON_ICNS" ]; then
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
    <key>CFBundleIconName</key>
    <string>GearApp</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>LSMinimumSystemVersion</key>
    <string>${MINIMUM}</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSUserNotificationAlertStyle</key>
    <string>alert</string>
</dict>
</plist>
EOF

# Sign GearApp.app with a stable self-signed Code Signing identity so macOS
# preserves Input Monitoring & Notification Center permissions across rebuilds.
# Priority:
#   1) Explicit GEARAPP_CODESIGN_IDENTITY env var
#   2) Local "Dino VN" identity in Keychain (packaging/make-signing-cert.sh)
#   3) Ad-hoc fallback with explicit bundle identifier
SIGN_IDENTITY="${GEARAPP_CODESIGN_IDENTITY:-}"
SIGN_KEYCHAIN="${GEARAPP_CODESIGN_KEYCHAIN:-}"
if [ -z "$SIGN_IDENTITY" ]; then
  if [ -n "$SIGN_KEYCHAIN" ]; then
    SIGN_IDENTITY="$(security find-identity -p codesigning "$SIGN_KEYCHAIN" 2>/dev/null | awk '/"Dino VN"/ {print $2; exit}')"
    if [ -z "$SIGN_IDENTITY" ]; then
      SIGN_IDENTITY="$(security find-identity -p codesigning "$SIGN_KEYCHAIN" 2>/dev/null | awk '/^[[:space:]]*1\)/ {print $2; exit}')"
    fi
  else
    SIGN_IDENTITY="$(security find-identity -p codesigning 2>/dev/null | awk '/"Dino VN"/ {print $2; exit}')"
  fi
  if [ -z "$SIGN_IDENTITY" ]; then
    SIGN_IDENTITY="-"
  fi
fi
echo "Signing GearApp.app with identity: $SIGN_IDENTITY"
CODESIGN_ARGS=(--force --deep --sign "$SIGN_IDENTITY" --identifier "com.dino.gearapp")
if [ -n "$SIGN_KEYCHAIN" ] && [ "$SIGN_IDENTITY" != "-" ]; then
  CODESIGN_ARGS+=(--keychain "$SIGN_KEYCHAIN")
fi
codesign "${CODESIGN_ARGS[@]}" "$APP_DIR"
# What macOS knows the app by. It has to name the certificate of signing-cert.sha1, or everybody has to
# allow the app again with this version.
codesign -d -r- "$APP_DIR"
if [ -n "$SIGN_KEYCHAIN" ]; then
  codesign -d -r- "$APP_DIR" 2>&1 | grep -i "$(tr -d '[:space:]' < "$SCRIPT_DIR/../signing-cert.sha1")" >/dev/null \
    || { echo "package-dmg: signed with another certificate than the versions before" >&2; exit 1; }
fi

# 1. Auto-update tar.gz archive containing the full signed GearApp.app bundle
#    so Info.plist, Assets.car, and _CodeSignature stay valid after self-update.
COPYFILE_DISABLE=1 tar -C "$STAGE_DIR" -czf "$OUT_DIR/GearApp-macos-${ARCH_LABEL}.tar.gz" GearApp.app

# 2. Drag-and-drop macOS .dmg installer.
DMG_ROOT="$STAGE_DIR/dmg"
mkdir -p "$DMG_ROOT/.background"
cp -R "$APP_DIR" "$DMG_ROOT/GearApp.app"
ln -s /Applications "$DMG_ROOT/Applications"
if [ -f "$DMG_BACKGROUND" ]; then
  cp "$DMG_BACKGROUND" "$DMG_ROOT/.background/background.png"
fi

DMG_OUT="$OUT_DIR/GearApp-${VERSION}-macos-${ARCH_LABEL}.dmg"
RW_DMG="$STAGE_DIR/GearApp-${VERSION}-${ARCH_LABEL}-rw.dmg"
rm -f "$DMG_OUT" "$RW_DMG"
# The Macs of GitHub sometimes answer "Resource busy" here.
for attempt in 1 2 3 4; do
  if hdiutil create -volname "GearApp ${VERSION}" -srcfolder "$DMG_ROOT" -ov -format UDRW "$RW_DMG" >/dev/null; then break; fi
  if [ "$attempt" = 4 ]; then echo "ERROR: hdiutil create failed ${attempt} times" >&2; exit 1; fi
  echo "hdiutil create attempt ${attempt} failed; retrying..." >&2
  sleep $((attempt * 5))
done

# Give the drag-and-drop disk a predictable, polished Finder layout. This is
# best-effort because headless macOS runners may not have Finder available.
if ATTACH_OUTPUT="$(hdiutil attach -readwrite -noverify -noautoopen "$RW_DMG" 2>/dev/null)"; then
  ATTACH_DEV="$(printf '%s\n' "$ATTACH_OUTPUT" | awk '/^\/dev\/disk/ {print $1; exit}')"
  MOUNT_POINT="$(printf '%s\n' "$ATTACH_OUTPUT" | sed -n 's#^.*\(/Volumes/.*\)$#\1#p' | tail -1)"
fi
if [ -n "$MOUNT_POINT" ] && [ -d "$MOUNT_POINT" ]; then
  cp "$ICON_ICNS" "$MOUNT_POINT/.VolumeIcon.icns" 2>/dev/null || true
  if command -v SetFile >/dev/null 2>&1; then
    SetFile -a C "$MOUNT_POINT" >/dev/null 2>&1 || true
  fi
fi
if [ -n "$MOUNT_POINT" ] && [ -d "$MOUNT_POINT" ] && command -v osascript >/dev/null 2>&1; then
  osascript <<OSA >/dev/null 2>&1 || true
tell application "Finder"
  tell disk "GearApp ${VERSION}"
    open
    set current view of container window to icon view
    set toolbar visible of container window to false
    set statusbar visible of container window to false
    set bounds of container window to {120, 90, 920, 570}
    set arrangement of icon view options to not arranged
    set icon size of icon view options to 128
    if exists file ".background:background.png" then
      set background picture of icon view options to file ".background:background.png"
    end if
    set position of item "GearApp.app" to {245, 270}
    set position of item "Applications" to {635, 270}
    close
  end tell
end tell
OSA
fi
DETACH_TARGET="${ATTACH_DEV:-$MOUNT_POINT}"
if [ -n "$DETACH_TARGET" ]; then
  sync
  sleep 1
  DETACHED=0
  for attempt in 1 2 3 4 5; do
    if hdiutil detach "$DETACH_TARGET" -quiet >/dev/null 2>&1; then
      DETACHED=1
      break
    fi
    sleep 2
  done
  if [ "$DETACHED" -ne 1 ]; then
    hdiutil detach "$DETACH_TARGET" -force -quiet >/dev/null 2>&1 || true
    sleep 2
  fi
  ATTACH_DEV=""
  MOUNT_POINT=""
fi

CONVERT_OK=0
for attempt in 1 2 3; do
  rm -f "$DMG_OUT"
  if hdiutil convert "$RW_DMG" -format UDZO -imagekey zlib-level=9 -ov -o "$DMG_OUT" >/dev/null; then
    CONVERT_OK=1
    break
  fi
  echo "hdiutil convert attempt ${attempt} failed; retrying..." >&2
  sleep 3
done
if [ "$CONVERT_OK" -ne 1 ]; then
  echo "ERROR: hdiutil convert failed after 3 attempts" >&2
  exit 1
fi

echo "Built macOS artifacts:"
ls -lh "$OUT_DIR/GearApp-macos-${ARCH_LABEL}.tar.gz" "$DMG_OUT"
