#!/bin/sh
# Installs the Blood compiler the CI uses into ~/.blood and gets the packages of package.lock.
# Blood's installer checks what it downloads.
set -eu
VERSION=0.0.26  # The one package.lock was written with.
SUM=274a4dcb8b763c0f565110f77aa764f26b1d46dd071cbed569ecf195ede8adb3
# That of install.ps1, read from here by packaging/windows/ci-tools.ps1.
# WINDOWS_SUM=1c80c4dfb0140b60b75ca2821d3651321e045806b4325b7913be9db40be9d156
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
curl -fsSL --retry 3 "https://raw.githubusercontent.com/anomalyco/blood/v$VERSION/tools/install/install.sh" -o "$dir/install.sh"
if command -v sha256sum >/dev/null 2>&1; then got=$(sha256sum "$dir/install.sh"); else got=$(shasum -a 256 "$dir/install.sh"); fi
[ "${got%% *}" = "$SUM" ] || { echo "install-blood: unexpected installer" >&2; exit 1; }
sh "$dir/install.sh" --version "$VERSION"
cd "$(dirname "$0")/.."
"$HOME/.blood/bin/blood" pkg fetch
if [ -n "${GITHUB_PATH:-}" ]; then echo "$HOME/.blood/bin" >> "$GITHUB_PATH"; fi
