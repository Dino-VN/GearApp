#!/usr/bin/env bash
# Builds static hidapi and libsodium for one architecture, so GearApp.app needs no library of its own.
# Usage: libs.sh <arm64|x64> <out_dir>
set -euo pipefail
case "${1:?arm64 or x64}" in arm64) ARCH=arm64 HOST=aarch64-apple-darwin ;; x64) ARCH=x86_64 HOST=x86_64-apple-darwin ;; *) echo "libs: arm64 or x64" >&2; exit 2 ;; esac
mkdir -p "${2:?out dir}"
OUT="$(cd "$2" && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
FLAGS="-arch $ARCH -mmacosx-version-min=$(cat "$(dirname "${BASH_SOURCE[0]}")/minimum-macos") -O2"

git init -q "$WORK/hidapi"
git -C "$WORK/hidapi" fetch -q --depth 1 https://github.com/libusb/hidapi.git 750c87abb03282a237297052b84522e6bb3c0616 # 0.16.0
git -C "$WORK/hidapi" checkout -q FETCH_HEAD
# shellcheck disable=SC2086
clang $FLAGS -I"$WORK/hidapi/hidapi" -I"$WORK/hidapi/mac" -c "$WORK/hidapi/mac/hid.c" -o "$WORK/hid.o"
rm -f "$OUT/libhidapi.a"
ar rcs "$OUT/libhidapi.a" "$WORK/hid.o"

curl -fsSL --retry 3 https://github.com/jedisct1/libsodium/releases/download/1.0.23-RELEASE/libsodium-1.0.23.tar.gz -o "$WORK/sodium.tar.gz"
echo "7a43b97568d3a6b6dbfe1ccef8f13a7a0a04d8ec06499c0353014d5bfe47adf4  $WORK/sodium.tar.gz" | shasum -a 256 -c - >/dev/null
mkdir "$WORK/sodium"
tar -xzf "$WORK/sodium.tar.gz" -C "$WORK/sodium" --strip-components 1
(cd "$WORK/sodium" && ./configure --host="$HOST" --disable-shared --enable-static --prefix="$WORK/prefix" CC=clang CFLAGS="$FLAGS" LDFLAGS="-arch $ARCH" && make -j"$(sysctl -n hw.ncpu)" install) >"$WORK/sodium.log" 2>&1 || { tail -40 "$WORK/sodium.log" >&2; exit 1; }
cp "$WORK/prefix/lib/libsodium.a" "$OUT/"
lipo -info "$OUT/libhidapi.a" "$OUT/libsodium.a"
