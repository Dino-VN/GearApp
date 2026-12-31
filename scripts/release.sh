#!/usr/bin/env bash
# Publishes a version, from Linux or Git Bash on Windows:
#   bash scripts/release.sh 2.3.2 whats-new.md "what changed, for the commit"
# whats-new.md has the news below <!-- vi --> and <!-- en -->, see src/app/whats_new.blood; the Vietnamese part also
# becomes the text of the release. Commit the changes first: this only commits the version.
# Tests, pushes, then GitHub builds and starts it for Windows, macOS and Linux, all from this commit. The release stays a
# draft until every file is up and has the right checksum. After a failure, start it again: what is done is not done twice.
# With DRAFT=1 it stops at the draft, to look at it and at the pictures; the same command without it publishes.
#   BLOOD: another command than `blood` for the tests here.
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION="${1:?version}"; NEWS="$(realpath "${2:?whats-new.md}")"; TITLE="${3:?what changed}"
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
# Two at a time would mix their files in one draft.
mkdir "$WORK/running" 2>/dev/null || fail "$TAG is being published already; if not, remove $WORK/running"
trap 'rmdir "$WORK/running"' EXIT

if [ "$(cat "$WORK/tested" 2>/dev/null)" != "$SHA" ]; then
  say "check and tests"
  "${BLOOD:-blood}" check
  bash scripts/test-all.sh || fail "tests"
  echo "$SHA" >"$WORK/tested"
fi

git push -q origin "$SHA:refs/heads/v2"
# The newest run of a workflow for this commit that did not fail. GitHub keeps the files of a run for some time only: one
# that ended without all of those named after the workflow is of no use.
run_of() {
  local flow="$1" found id state names name; shift
  found="$(gh run list --workflow "$flow" --commit "$SHA" --json databaseId,status,conclusion,event -q "[.[] | select((.status != \"completed\" or .conclusion == \"success\") and (\"$flow\" == \"ci.yml\" or .event == \"workflow_dispatch\"))][0] | select(.) | \"\(.databaseId) \(.status)\"")"
  read -r id state <<<"$found" || true
  [ -n "$id" ] || return 0
  if [ "$state" = completed ]; then
    names="$(gh api "repos/{owner}/{repo}/actions/runs/$id/artifacts?per_page=100" -q '.artifacts[] | select(.expired | not) | .name')"
    for name in "$@"; do grep -qxF "$name" <<<"$names" || return 0; done
  fi
  echo "$id"
}
MAC=(macos.yml GearApp-macos-arm64 GearApp-macos-x64); WINDOWS=(windows.yml GearApp-windows-x64); LINUX=(linux.yml GearApp-linux-x64)
[ -n "$(run_of "${MAC[@]}")" ] || gh workflow run macos.yml --ref v2
[ -n "$(run_of "${WINDOWS[@]}")" ] || gh workflow run windows.yml --ref v2
[ -n "$(run_of "${LINUX[@]}")" ] || gh workflow run linux.yml --ref v2

finish() {
  local id="" i
  for i in $(seq 24); do
    id="$(run_of "$@")"; [ -z "$id" ] || break
    # A push starts it, but not one of a commit that is already there.
    if [ "$i" = 12 ] && [ "$1" = ci.yml ]; then gh workflow run ci.yml --ref v2 >&2; fi
    sleep 5
  done
  [ -n "$id" ] || fail "no run of $1 for $SHA, or it failed"
  say "waiting for $1, run $id" >&2
  gh run watch "$id" --exit-status --interval 20 >/dev/null || fail "$1: gh run view $id --log-failed"
  echo "$id"
}
finish ci.yml >/dev/null
mac="$(finish "${MAC[@]}")"
windows="$(finish "${WINDOWS[@]}")"
linux="$(finish "${LINUX[@]}")"

UP="$(mktemp -d)"; BACK="$(mktemp -d)"
trap 'rm -rf "$UP" "$BACK"; rmdir "$WORK/running"' EXIT
for arch in arm64 x64; do gh run download "$mac" -n "GearApp-macos-$arch" -D "$UP"; done
gh run download "$windows" -n GearApp-windows-x64 -D "$UP"
gh run download "$linux" -n GearApp-linux-x64 -D "$UP"
FILES=("GearApp-$VERSION-macos-arm64.dmg" "GearApp-$VERSION-macos-x64.dmg" "GearApp-$VERSION-windows-x64-setup.exe" GearApp-macos-arm64.tar.gz GearApp-macos-x64.tar.gz GearApp-windows-x64.zip "GearApp-$VERSION-linux-x64.AppImage" GearApp-linux-x64.AppImage)
(cd "$UP" && sha256sum -b "${FILES[@]}" >SHA256SUMS.txt)
cp "$NEWS" "$UP/whats-new.md"
{
  sed -n '/<!-- vi -->/,/<!-- en -->/p' "$NEWS" | sed '/^<!-- .. -->$/d'
  cat <<T
## Tải về

- Windows 64-bit: \`GearApp-$VERSION-windows-x64-setup.exe\`
- macOS 14.4 trở lên, chip Apple: \`GearApp-$VERSION-macos-arm64.dmg\`
- macOS 14.4 trở lên, chip Intel: \`GearApp-$VERSION-macos-x64.dmg\`
- Linux 64-bit (Ubuntu 24.04, Fedora 40, Arch hoặc mới hơn): \`GearApp-$VERSION-linux-x64.AppImage\`

Nếu đang dùng 2.1.7 trở lên, bạn có thể cập nhật ngay trong ứng dụng.
T
} >"$WORK/notes.md"

say "upload"
if [ -z "$draft" ]; then gh release create "$TAG" --draft --target "$SHA" --title "GearApp $VERSION" --notes-file "$WORK/notes.md"
else gh release edit "$TAG" --target "$SHA" --notes-file "$WORK/notes.md"; fi
gh release upload "$TAG" "$UP"/* --clobber
gh release download "$TAG" -D "$BACK"
# Compared with the files here and not with the checksums that came back: those may be of another build.
[ "$(ls "$UP" | wc -l)" = 10 ] || fail "not 10 files to publish; $TAG is still a draft"
diff -rq "$UP" "$BACK" || fail "$TAG has other files than these; it is still a draft"
[ "$(gh release view "$TAG" --json targetCommitish -q .targetCommitish)" = "$SHA" ] || fail "$TAG is for another commit; it is still a draft"
if [ -n "${DRAFT:-}" ]; then say "draft ready; pictures: gh run download <$mac, $windows or $linux> -p 'pictures-*' -D <folder>"; exit; fi
gh release edit "$TAG" --draft=false --latest
# Another computer could have put its own files there since they were compared.
there="$(gh release view "$TAG" --json assets -q '.assets[] | "\(.digest) \(.name)"' | sort)"
here="$(cd "$UP" && sha256sum * | sed 's/^\([0-9a-f]*\) [ *]/sha256:\1 /' | sort)"
[ "$there" = "$here" ] || { gh release edit "$TAG" --draft=true; fail "the files of $TAG were changed meanwhile; it is a draft again"; }
[ "$(gh api "repos/{owner}/{repo}/releases/latest" -q .tag_name)" = "$TAG" ] || fail "$TAG is out, but GitHub does not call it the latest"
say "$(gh release view "$TAG" --json url -q .url)"
