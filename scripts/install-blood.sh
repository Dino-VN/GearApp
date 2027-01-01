#!/bin/sh
# Installs the Blood compiler the CI uses into ~/.blood and gets the packages of package.lock.
# Blood's installer checks what it downloads.
set -eu
VERSION=0.0.30  # The one package.lock was written with.
SUM=aa370ee4ec5204e7c76273840e27af55ca55a72f8171f29de323aae0ad6a2a6e
# That of install.ps1, read from here by packaging/windows/ci-tools.ps1.
# WINDOWS_SUM=65312de2da87419dd4a60c38e50d41441c3e292e21a97235ced05e5b0eee9c50
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
curl -fsSL --retry 3 "https://raw.githubusercontent.com/anomalyco/blood/v$VERSION/tools/install/install.sh" -o "$dir/install.sh"
if command -v sha256sum >/dev/null 2>&1; then got=$(sha256sum "$dir/install.sh"); else got=$(shasum -a 256 "$dir/install.sh"); fi
[ "${got%% *}" = "$SUM" ] || { echo "install-blood: unexpected installer" >&2; exit 1; }
sh "$dir/install.sh" --version "$VERSION"
cd "$(dirname "$0")/.."
"$HOME/.blood/bin/blood" pkg fetch
if [ -n "${GITHUB_PATH:-}" ]; then echo "$HOME/.blood/bin" >> "$GITHUB_PATH"; fi
