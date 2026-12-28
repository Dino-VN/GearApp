#!/usr/bin/env bash
# Publishes a version, from Git Bash on Windows:
#   bash scripts/release.sh 2.3.2 whats-new.md "what changed, for the commit"
# whats-new.md has the news below <!-- vi --> and <!-- en -->, see src/app/whats_new.blood; the Vietnamese part also
# becomes the text of the release. Commit the changes first: this only commits the version.
# Tests, pushes, then builds for Windows here while GitHub builds for macOS. The release stays a draft until every file
# is up and has the right checksum. After a failure, start it again: what is done is not done twice.
# With DRAFT=1 it stops at the draft, to look at it and at the pictures of macOS; the same command without it publishes.
#   BLOOD_DEV, BLOOD_REL: `blood` with the C libraries, for tests and for a release (see packaging/windows/build-setup.ps1)
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION="${1:?version}"; NEWS="$(realpath "${2:?whats-new.md}")"; TITLE="${3:?what changed}"
DEV="${BLOOD_DEV:-$HOME/blood-setup/blood-dev.cmd}"
REL="${BLOOD_REL:-$HOME/blood-setup/blood-rel.cmd}"
INNO="${ISCC:-$HOME/blood-setup/inno/ISCC.exe}"
TAG="v$VERSION"
say() { echo "[$(date +%T)] $*"; }
fail() { echo "STOPPED: $*" >&2; exit 1; }

[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "'$VERSION' is not a version"
for mark in '<!-- vi -->' '<!-- en -->'; do grep -qF "$mark" "$NEWS" || fail "$NEWS lacks $mark"; done
[ "$(wc -c <"$NEWS")" -le 16384 ] || fail "$NEWS is over 16 KB, which the app does not read"
[ "$(git branch --show-current)" = v2 ] || fail "not on v2"
git fetch -q origin v2 --tags
[ "$(git rev-list --count HEAD..origin/v2)" = 0 ] || fail "origin/v2 has commits that are not here"
now="$(sed -n 's/.*version: "\([^"]*\)".*/\1/p' package.blood | head -1)"
[ "$(printf '%s\n' "$now" "$VERSION" | sort -V | tail -1)" = "$VERSION" ] || fail "$now is newer than $VERSION"
draft="$(gh release list -L 50 --json tagName,isDraft -q ".[] | select(.tagName == \"$TAG\") | .isDraft")"
[ "$draft" != false ] || fail "$TAG is already published"
[ -z "$(git status --porcelain -uno)" ] || fail "commit or put away the changes first"
git status --short | sed 's/^??/not in the release:/'

if [ "$now" != "$VERSION" ]; then
  # Without a name for git, that of the GitHub account.
  if ! git config user.email >/dev/null; then
    export GIT_AUTHOR_NAME="$(gh api user -q .login)" GIT_AUTHOR_EMAIL="$(gh api user -q '"\(.id)+\(.login)@users.noreply.github.com"')"
    export GIT_COMMITTER_NAME="$GIT_AUTHOR_NAME" GIT_COMMITTER_EMAIL="$GIT_AUTHOR_EMAIL"
  fi
  sed -i "s/version: \"$now\"/version: \"$VERSION\"/" package.blood
  sed -i "s/CURRENT_VERSION: str = \"$now\"/CURRENT_VERSION: str = \"$VERSION\"/" src/app/updater.blood
  git commit -qm "Version $VERSION: $TITLE" package.blood src/app/updater.blood
fi
grep -qF "CURRENT_VERSION: str = \"$VERSION\"" src/app/updater.blood || fail "src/app/updater.blood has another version"
SHA="$(git rev-parse HEAD)"
WORK="$PWD/dist/$TAG"
mkdir -p "$WORK"

if [ "$(cat "$WORK/tested" 2>/dev/null)" != "$SHA" ]; then
  say "check and tests"
  blood check
  BLOOD="$DEV" bash scripts/test-all.sh || fail "tests"
  echo "$SHA" >"$WORK/tested"
fi

git push -q origin "$SHA:refs/heads/v2"
# The newest run of a workflow for this commit that did not fail.
run_of() { gh run list --workflow "$1" --commit "$SHA" ${2:+--event "$2"} --json databaseId,status,conclusion -q '[.[] | select(.status != "completed" or .conclusion == "success")][0].databaseId // empty'; }
if [ -z "$(run_of macos.yml workflow_dispatch)" ]; then gh workflow run macos.yml --ref v2; fi

if [ "$(cat "$WORK/built" 2>/dev/null)" != "$SHA" ]; then
  say "Windows build"
  powershell -NoProfile -ExecutionPolicy Bypass -File packaging/windows/build-setup.ps1 -Blood "$(cygpath -w "$REL")" -Iscc "$(cygpath -w "$INNO")" >"$WORK/windows.log" 2>&1 || { tail -30 "$WORK/windows.log"; fail "Windows build"; }
  echo "$SHA" >"$WORK/built"
fi

finish() {
  local id="" i
  for i in $(seq 12); do id="$(run_of "$@")"; [ -z "$id" ] || break; sleep 5; done
  [ -n "$id" ] || fail "no run of $1 for $SHA, or it failed"
  say "waiting for $1, run $id" >&2
  gh run watch "$id" --exit-status --interval 20 >/dev/null || fail "$1: gh run view $id --log-failed"
  echo "$id"
}
finish ci.yml >/dev/null
mac="$(finish macos.yml workflow_dispatch)"

UP="$(mktemp -d)"; BACK="$(mktemp -d)"
trap 'rm -rf "$UP" "$BACK"' EXIT
for arch in arm64 x64; do gh run download "$mac" -n "GearApp-macos-$arch" -D "$UP"; done
cp "dist/GearApp-$VERSION-windows-x64-setup.exe" dist/GearApp-windows-x64.zip "$UP"
FILES=("GearApp-$VERSION-macos-arm64.dmg" "GearApp-$VERSION-macos-x64.dmg" "GearApp-$VERSION-windows-x64-setup.exe" GearApp-macos-arm64.tar.gz GearApp-macos-x64.tar.gz GearApp-windows-x64.zip)
(cd "$UP" && sha256sum -b "${FILES[@]}" >SHA256SUMS.txt)
cp "$NEWS" "$UP/whats-new.md"
{
  sed -n '/<!-- vi -->/,/<!-- en -->/p' "$NEWS" | sed '/^<!-- .. -->$/d'
  cat <<T
## Tải về

- Windows 64-bit: \`GearApp-$VERSION-windows-x64-setup.exe\`
- macOS 14.4 trở lên, chip Apple: \`GearApp-$VERSION-macos-arm64.dmg\`
- macOS 14.4 trở lên, chip Intel: \`GearApp-$VERSION-macos-x64.dmg\`

Nếu đang dùng 2.1.7 trở lên, bạn có thể cập nhật ngay trong ứng dụng.
T
} >"$WORK/notes.md"

say "upload"
if [ -z "$draft" ]; then gh release create "$TAG" --draft --target "$SHA" --title "GearApp $VERSION" --notes-file "$WORK/notes.md"
else gh release edit "$TAG" --target "$SHA" --notes-file "$WORK/notes.md"; fi
gh release upload "$TAG" "$UP"/* --clobber
gh release download "$TAG" -D "$BACK"
(cd "$BACK" && sha256sum --quiet -c SHA256SUMS.txt) || fail "a file came back different; $TAG is still a draft"
[ "$(ls "$BACK" | wc -l)" = 8 ] || fail "$TAG has not 8 files; it is still a draft"
if [ -n "${DRAFT:-}" ]; then say "draft ready; pictures: gh run download $mac -p 'pictures-*' -D <folder>"; exit; fi
gh release edit "$TAG" --draft=false --latest
[ "$(gh api "repos/{owner}/{repo}/releases/latest" -q .tag_name)" = "$TAG" ] || fail "$TAG is out, but GitHub does not call it the latest"
say "$(gh release view "$TAG" --json url -q .url)"
