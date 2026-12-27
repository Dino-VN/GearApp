#!/bin/sh
# The C libraries GearApp needs on Fedora, Debian or Ubuntu.
set -eu
if command -v apt-get >/dev/null 2>&1; then
  sudo apt-get update -q
  sudo apt-get install -yq --no-install-recommends libhidapi-dev libsodium-dev libfontconfig-dev libfreetype-dev libharfbuzz-dev libxkbcommon-dev libwayland-dev libxcb1-dev pkg-config
else
  sudo dnf install -y hidapi-devel libsodium-devel fontconfig-devel freetype-devel harfbuzz-devel libxkbcommon-devel wayland-devel libxcb-devel pkgconf-pkg-config
fi
