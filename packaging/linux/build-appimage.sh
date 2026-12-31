#!/usr/bin/env bash
# Builds dist/GearApp-<version>-linux-x64.AppImage, the installer, and the same file for the updater under a name without a version,
# dist/GearApp-linux-x64.AppImage. What opening it does is in AppRun.
# It runs where the C library is at least as new as here, so a release is built on Ubuntu 24.04: .github/workflows/linux.yml.
# Before: scripts/install-blood.sh and scripts/install-linux-deps.sh.
#   BLOOD: another command than `blood`.
set -euo pipefail
cd "$(dirname "$0")/../.."
[ "$(uname -m)" = x86_64 ] || { echo "only for x86_64 so far" >&2; exit 1; }
VERSION="$(sed -n 's/.*version: "\([^"]*\)".*/\1/p' package.blood | head -1)"
grep -qF "CURRENT_VERSION: str = \"$VERSION\"" src/app/updater.blood || { echo "package.blood and app/updater.blood disagree about the version" >&2; exit 1; }

# Beside the program, and not carried by every desktop. The other libraries belong to the system: those of the screen have
# to fit its drivers.
BUNDLED='libwgpu_native.so libsodium.so libhidapi-hidraw.so libxcb-randr.so'
SYSTEM='linux-vdso.so ld-linux-x86-64.so libc.so libm.so libdl.so libpthread.so libgcc_s.so libxcb.so libwayland-client.so libxkbcommon.so libharfbuzz.so libfontconfig.so libfreetype.so libdbus-1.so libudev.so'

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK" native/common/vault_shares.inc' EXIT
fetch() {
  curl -fsSL --retry 3 "$1" -o "$2"
  echo "$3  $2" | sha256sum -c - >/dev/null
}
fetch https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage "$WORK/appimagetool" ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
fetch https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 "$WORK/runtime" 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

# Blood takes no $ORIGIN from a package, so the compiler gets it here. The old kind of path counts for the libraries of the
# libraries as well, and comes before that of the interface to /usr/local.
cc="$(command -v clang-19 || command -v clang)"
cat >"$WORK/cc" <<C
#!/bin/sh
exec "$cc" -Wno-unused-command-line-argument -Wl,--disable-new-dtags '-Wl,-rpath,\$ORIGIN/lib' "\$@"
C
chmod +x "$WORK/cc"

DIR="$WORK/GearApp.AppDir"
mkdir -p "$DIR/app/lib"
python3 scripts/vault-key.py
BLOOD_CC="$WORK/cc" "${BLOOD:-blood}" build gearapp.main --release -o "$DIR/app/gearapp"
rm -f native/common/vault_shares.inc

ldd "$DIR/app/gearapp" | while read -r name _ path _; do
  short="$(basename "$name" | sed 's/\.so.*/.so/')"
  case " $BUNDLED " in *" $short "*) cp -L "$path" "$DIR/app/lib/$name" ;; esac
done
for name in $BUNDLED; do ls "$DIR/app/lib/$name"* >/dev/null; done
for name in $(objdump -p "$DIR/app/gearapp" "$DIR"/app/lib/* | awk '$1 == "NEEDED" {print $2}' | sort -u); do
  short="${name%%.so*}.so"
  case " $BUNDLED $SYSTEM " in *" $short "*) ;; *) echo "gearapp needs $name: bundle it, or list it with those of the system" >&2; exit 1 ;; esac
done
# Not `grep -q`: it ends early, and objdump then fails for want of a reader.
[ -n "$(objdump -p "$DIR/app/gearapp" | grep -F 'RPATH                $ORIGIN/lib')" ] || { echo "gearapp does not look beside itself for its libraries" >&2; exit 1; }
strip --strip-unneeded "$DIR"/app/lib/*

echo "$VERSION" >"$DIR/app/version"
cp LICENSE "$DIR/app/"
# What the bars of the desktops read from there, so that it is updated with the app.
cp -R packaging/linux/desktop "$DIR/app/desktop"
cp packaging/linux/AppRun packaging/linux/gearapp.desktop "$DIR/"
# Whatever the checkout says: without it nothing of the AppImage starts.
chmod 755 "$DIR/AppRun"
python3 - assets/icons/gearapp.ico "$DIR/gearapp.png" <<'P'
# The picture of 256 pixels, a PNG inside the icon of Windows.
import struct, sys
raw = open(sys.argv[1], "rb").read()
for i in range(struct.unpack_from("<H", raw, 4)[0]):
    width, size, at = struct.unpack_from("<B7xII", raw, 6 + 16 * i)
    if width == 0:
        open(sys.argv[2], "wb").write(raw[at : at + size])
        sys.exit()
sys.exit("no picture of 256 pixels")
P
ln -s gearapp.png "$DIR/.DirIcon"

mkdir -p dist
OUT="dist/GearApp-$VERSION-linux-x64.AppImage"
rm -f "$OUT"
chmod +x "$WORK/appimagetool"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$WORK/appimagetool" --no-appstream --runtime-file "$WORK/runtime" "$DIR" "$OUT" >"$WORK/log" 2>&1 || { cat "$WORK/log"; exit 1; }
chmod 755 "$OUT"
# Anew, as one that runs cannot be written to.
rm -f dist/GearApp-linux-x64.AppImage
cp "$OUT" dist/GearApp-linux-x64.AppImage
echo "newest C library function: $(objdump -T "$DIR/app/gearapp" "$DIR"/app/lib/* | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)"
ls -l "$OUT"
