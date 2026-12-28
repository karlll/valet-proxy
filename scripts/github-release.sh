#!/bin/sh
# Create the GitHub release <tag> with the notes on stdin and the files in
# target/dist/<tag>/ (scripts/build-dist.sh), or complete one that exists: a file already
# on the release is skipped, never replaced, since SHA256SUMS describes what was uploaded.
# Run by scripts/release.sh --publish, after the tag is pushed.
#
#   scripts/github-release.sh <tag> < notes.md
set -eu

cd "$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"

die() {
  echo "github-release: $*" >&2
  exit 1
}

[ $# = 1 ] || die "usage: scripts/github-release.sh <tag> < notes.md"
tag=$1
dist=target/dist/$tag
files="valet-$tag-macos-arm64.tar.gz valet-$tag-linux-x86_64.tar.gz THIRD-PARTY-NOTICES.txt SHA256SUMS"

if gh release view "$tag" > /dev/null 2>&1; then
  echo "github-release: the release $tag exists"
  cat > /dev/null
else
  for f in $files; do
    [ -f "$dist/$f" ] || die "$dist/$f is missing; a release's files are built before its tag"
  done
  # shellcheck disable=SC2046 # one path per file
  gh release create "$tag" --verify-tag --title "$tag" --notes-file - \
    $(for f in $files; do echo "$dist/$f"; done)
fi
uploaded=$(gh release view "$tag" --json assets --jq '.assets[].name')
for f in $files; do
  if printf '%s\n' "$uploaded" | grep -qxF "$f"; then
    continue
  fi
  [ -f "$dist/$f" ] || die "$dist/$f is missing, and not on the release $tag"
  gh release upload "$tag" "$dist/$f"
done
echo "github-release: $tag has $files"
