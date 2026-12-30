#!/bin/sh
# Installs the Blood compiler the CI uses into ~/.blood and gets the packages of package.lock.
# Blood's installer checks what it downloads.
set -eu
VERSION=0.0.28  # The one package.lock was written with.
SUM=29e42b571c5a519500dd65a94a285d20ade25f9a953f78c935f139309b526251
# That of install.ps1, read from here by packaging/windows/ci-tools.ps1.
# WINDOWS_SUM=f61a2ef0cac6a53b01fede3aec66e14a67085d99371b6b1c7f7e8d3a12a784af
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
curl -fsSL --retry 3 "https://raw.githubusercontent.com/anomalyco/blood/v$VERSION/tools/install/install.sh" -o "$dir/install.sh"
if command -v sha256sum >/dev/null 2>&1; then got=$(sha256sum "$dir/install.sh"); else got=$(shasum -a 256 "$dir/install.sh"); fi
[ "${got%% *}" = "$SUM" ] || { echo "install-blood: unexpected installer" >&2; exit 1; }
sh "$dir/install.sh" --version "$VERSION"
cd "$(dirname "$0")/.."
"$HOME/.blood/bin/blood" pkg fetch
if [ -n "${GITHUB_PATH:-}" ]; then echo "$HOME/.blood/bin" >> "$GITHUB_PATH"; fi
