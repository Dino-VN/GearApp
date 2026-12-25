#!/bin/sh
# Installs the Blood compiler the CI uses into ~/.blood and gets the packages of package.lock.
# Blood's installer checks what it downloads.
set -eu
VERSION=0.0.22  # The one package.lock was written with.
SUM=1ea6e84a721766502bac2cdcb22c96eb5157e161f321ef13d95f656d68ffc6cd
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
curl -fsSL --retry 3 "https://raw.githubusercontent.com/anomalyco/blood/v$VERSION/tools/install/install.sh" -o "$dir/install.sh"
if command -v sha256sum >/dev/null 2>&1; then got=$(sha256sum "$dir/install.sh"); else got=$(shasum -a 256 "$dir/install.sh"); fi
[ "${got%% *}" = "$SUM" ] || { echo "install-blood: unexpected installer" >&2; exit 1; }
sh "$dir/install.sh" --version "$VERSION"
cd "$(dirname "$0")/.."
"$HOME/.blood/bin/blood" pkg fetch
if [ -n "${GITHUB_PATH:-}" ]; then echo "$HOME/.blood/bin" >> "$GITHUB_PATH"; fi
