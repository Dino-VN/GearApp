#!/bin/sh
# Native libraries for the app, including the Linux renderer used by Blood UI.
set -eu
arch=$(uname -m)
case "$arch" in
  x86_64) sum=95a4d90c071005a98d03eab348beaa6b07e16eb00d1dcdb9f8348f75eb97ec5a ;;
  aarch64) sum=015fcdf1dbae82e614a783cc38017e5399ae0927a889fe9b69c9b664bc61b47a ;;
  *) echo "No wgpu-native release for $arch" >&2; exit 1 ;;
esac

if command -v apt-get >/dev/null 2>&1; then
  sudo apt-get update -q
  # The renderer embeds WGSL shaders with C23 #embed, which needs Clang 19+.
  clang=clang
  if apt-cache show clang-19 >/dev/null 2>&1; then clang=clang-19; fi
  sudo apt-get install -yq --no-install-recommends "$clang" lld curl unzip libhidapi-dev libsodium-dev libfontconfig-dev libfreetype-dev libharfbuzz-dev libxkbcommon-dev libwayland-dev libxcb1-dev libxcb-randr0-dev libdbus-1-dev pkg-config libvulkan1 mesa-vulkan-drivers
elif command -v pacman >/dev/null 2>&1; then
  sudo pacman -S --needed clang lld curl unzip hidapi libsodium fontconfig freetype2 harfbuzz libxkbcommon wayland libxcb dbus pkgconf vulkan-icd-loader
elif command -v dnf >/dev/null 2>&1; then
  sudo dnf install -y clang lld curl unzip hidapi-devel libsodium-devel fontconfig-devel freetype-devel harfbuzz-devel libxkbcommon-devel wayland-devel libxcb-devel dbus-devel pkgconf-pkg-config vulkan-loader mesa-vulkan-drivers
else
  echo "Install the Linux development libraries with apt, pacman or dnf" >&2
  exit 1
fi

# Blood UI detects the headers at compile time and links with /usr/local/lib on its run path.
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
curl -fsSL --retry 3 "https://github.com/gfx-rs/wgpu-native/releases/download/v29.0.1.1/wgpu-linux-$arch-release.zip" -o "$dir/wgpu.zip"
printf '%s  %s\n' "$sum" "$dir/wgpu.zip" | sha256sum -c -
unzip -q "$dir/wgpu.zip" include/webgpu/webgpu.h include/webgpu/wgpu.h lib/libwgpu_native.so -d "$dir"
sudo install -Dm644 -t /usr/local/include/webgpu "$dir/include/webgpu/webgpu.h" "$dir/include/webgpu/wgpu.h"
sudo install -Dm644 "$dir/lib/libwgpu_native.so" /usr/local/lib/libwgpu_native.so
