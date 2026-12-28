#!/bin/sh
# Cut a valet release: checks, then `cargo release` (release.toml) for the version bump,
# the changelog, the binaries (scripts/build-dist.sh, D50), the commit and the tag
# v<X.Y.Z>; with --publish, also everything that leaves this machine. See D40 in
# docs/architecture.md.
#
#   scripts/release.sh <patch|minor|major|X.Y.Z>            check, bump, commit, tag
#   scripts/release.sh <patch|minor|major|X.Y.Z> --publish  the same, then publish
#   scripts/release.sh --publish                            publish the version tagged at HEAD
#
# Publishing is: push main and the tag, `cargo publish`, a GitHub release with the version's
# changelog section and the files in target/dist/v<X.Y.Z>/. Steps already done, and files
# already uploaded, are skipped, so after a failure run the last form.
set -eu

cd "$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"

crate=valet-proxy
index_url=https://index.crates.io/va/le/$crate
number='(0|[1-9][0-9]*)'
version_re="^$number\.$number\.$number\$"

die() {
  echo "release: $*" >&2
  exit 1
}

usage() {
  die "usage: scripts/release.sh <patch|minor|major|X.Y.Z> [--publish] | --publish"
}

is_version() {
  printf '%s\n' "$1" | grep -Eq "$version_re"
}

# The version in [package] of Cargo.toml.
crate_version() {
  awk '/^\[/ { s = ($0 == "[package]") }
       s && /^version *=/ { gsub(/.*= *"|".*/, ""); print; exit }' Cargo.toml
}

# The body of "## [<name>]" in the changelog, without its heading. Wrapped list items are
# joined to one line, since GitHub shows a newline in release notes as a line break.
changelog_section() {
  awk -v h="## [$1]" '
    function flush() { if (have) print line; have = 0 }
    index($0, h) == 1 { s = 1; next }
    s && (/^## / || /^\[[^]]*\]: /) { exit }
    !s { next }
    have && /^ +[^ ]/ && !/^ +[-*] / { sub(/^ +/, ""); line = line " " $0; next }
    { flush(); line = $0; have = 1 }
    END { flush() }' CHANGELOG.md
}

# HEAD carries the tag v<X.Y.Z> of the version in Cargo.toml. Sets version and tag.
check_tagged() {
  version=$(crate_version)
  is_version "$version" || die "Cargo.toml's version '$version' is not X.Y.Z"
  tag=v$version
  tagged=$(git rev-parse -q --verify "refs/tags/$tag^{commit}") || die "there is no tag $tag"
  [ "$tagged" = "$(git rev-parse HEAD)" ] || die "tag $tag is not at HEAD"
}

level=
publish=0
for arg in "$@"; do
  case $arg in
    --publish) publish=1 ;;
    -*) usage ;;
    *) [ -z "$level" ] || usage; level=$arg ;;
  esac
done
[ -n "$level" ] || [ $publish = 1 ] || usage
case $level in
  '' | patch | minor | major) ;;
  *) is_version "$level" || die "'$level' is not patch, minor, major or X.Y.Z" ;;
esac

[ "$(git symbolic-ref --short HEAD 2>/dev/null)" = main ] || die "not on main"
[ -z "$(git status --porcelain)" ] || die "the working tree has changes; commit or stash them"
git fetch --quiet origin main
[ -z "$(git rev-list HEAD..FETCH_HEAD)" ] || die "main is behind origin/main; pull first"
if [ $publish = 1 ]; then
  gh auth status > /dev/null 2>&1 || die "gh is missing or not logged in (gh auth login)"
fi

if [ -n "$level" ]; then
  changelog_section Unreleased | grep -q '^- ' ||
    die "CHANGELOG.md: nothing under [Unreleased]; describe the release first"

  echo "release: running the checks"
  cargo fmt --check
  cargo build --locked
  cargo clippy --locked --all-targets -- -D warnings
  cargo test --locked
  # Not `cargo publish --dry-run`: the version here is still the previous, published one.
  cargo package --locked
  # Docker, the signing identity and the notary profile, before the version changes.
  scripts/build-dist.sh --check

  before=$(git rev-parse HEAD)
  # Shows the new version and asks before it changes anything. Its pre-release-hook
  # builds the binaries.
  if ! cargo release "$level" --execute || [ "$(git rev-parse HEAD)" = "$before" ]; then
    # The tree was clean: put back what the bump changed before the build failed.
    git checkout --quiet HEAD -- Cargo.toml Cargo.lock CHANGELOG.md
    die "cargo release made no commit; nothing released"
  fi
  check_tagged
  cargo test --locked --test changelog
  echo "release: committed and tagged $tag"
fi

if [ $publish = 0 ]; then
  echo "release: nothing pushed. To publish $tag: scripts/release.sh --publish"
  exit 0
fi

check_tagged
notes=$(changelog_section "$version")
[ -n "$notes" ] || die "CHANGELOG.md has no section for $version"

echo "release: pushing main and $tag"
git push --atomic origin main "refs/tags/$tag"

published=$(curl -fsS "$index_url") || die "cannot read the crates.io index"
if printf '%s\n' "$published" | grep -qF "\"vers\":\"$version\""; then
  echo "release: $crate $version is already on crates.io"
else
  cargo publish --locked
fi

printf '%s\n' "$notes" | scripts/github-release.sh "$tag"

echo "release: published $tag. To announce it:"
echo "  herald publish --app $crate --version $version --notes '<what is new>' \\"
echo "    --link https://github.com/karlll/$crate/releases/tag/$tag"
