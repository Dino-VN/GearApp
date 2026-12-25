#!/bin/sh
# Installs the Blood compiler the CI uses into ~/.blood. Its installer checks what it downloads.
set -eu
VERSION=0.0.23
SUM=efcfc001edd1fe2ca77705a0efbed7b780ce7efc7516ed6d64ec13699e1c6fc3
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
curl -fsSL --retry 3 "https://raw.githubusercontent.com/anomalyco/blood/v$VERSION/tools/install/install.sh" -o "$dir/install.sh"
if command -v sha256sum >/dev/null 2>&1; then got=$(sha256sum "$dir/install.sh"); else got=$(shasum -a 256 "$dir/install.sh"); fi
[ "${got%% *}" = "$SUM" ] || { echo "install-blood: unexpected installer" >&2; exit 1; }
sh "$dir/install.sh" --version "$VERSION"
if [ -n "${GITHUB_PATH:-}" ]; then echo "$HOME/.blood/bin" >> "$GITHUB_PATH"; fi
