#!/bin/sh
# Build the files of a valet release (D50): a macOS binary, signed and notarised, and a
# static Linux binary built in Docker, each packed with README, LICENSE and
# THIRD-PARTY-NOTICES.txt, plus SHA256SUMS. They go to target/dist/v<version>/.
#
#   scripts/build-dist.sh [--no-notarize]        a dry run, for the version in Cargo.toml
#   scripts/build-dist.sh --check                only check that a build can run here
#   scripts/build-dist.sh --release <version>    from release.toml's pre-release-hook,
#                                                after the bump and before the commit
#
# Settings, from the environment:
#   VALET_SIGN_IDENTITY   the codesign identity (default "Developer ID Application",
#                         which matches the one Developer ID certificate in the keychain)
#   VALET_NOTARY_PROFILE  the notarytool keychain profile (default "notary"); make it once
#                         with: xcrun notarytool store-credentials notary --apple-id <id>
#                         --team-id <team>, and an app-specific password
set -eu

cd "$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"

mac=aarch64-apple-darwin
linux=x86_64-unknown-linux-musl
# rust:1.99.0-alpine, pinned. Its rustc must be the local one, whose standard library notices
# go into THIRD-PARTY-NOTICES.txt: after a toolchain update, pin the matching image.
image=rust@sha256:0cce0a5e0e8ba67b455257a3a02a1d99005f382748789d6464460028810f1627
identity=${VALET_SIGN_IDENTITY:-Developer ID Application}
profile=${VALET_NOTARY_PROFILE:-notary}

die() {
  echo "build-dist: $*" >&2
  exit 1
}

crate_version() {
  awk '/^\[/ { s = ($0 == "[package]") }
       s && /^version *=/ { gsub(/.*= *"|".*/, ""); print; exit }' Cargo.toml
}

mode=dry
notarize=1
version=
while [ $# -gt 0 ]; do
  case $1 in
    --check) mode=check ;;
    --no-notarize) notarize=0 ;;
    --release)
      mode=release
      [ $# -ge 2 ] || die "--release needs a version"
      version=$2
      shift
      ;;
    *) die "usage: scripts/build-dist.sh [--no-notarize] | --check | --release <version>" ;;
  esac
  shift
done

if [ $mode = release ] && [ "${DRY_RUN:-false}" = true ]; then
  echo "build-dist: cargo release dry run; nothing built"
  exit 0
fi
[ $mode = release ] || version=$(crate_version)
[ "$(crate_version)" = "$version" ] || die "Cargo.toml has $(crate_version), not $version"
[ $mode != release ] || [ $notarize = 1 ] || die "a release is always notarised"

# --- What a build needs, checked before anything is built --------------------------------

[ "$(uname -sm)" = "Darwin arm64" ] || die "the macOS binary is built on an arm64 Mac"
command -v docker > /dev/null || die "docker not found"
docker info > /dev/null 2>&1 || die "docker is not running"
command -v python3 > /dev/null || die "python3 not found"
rustup target list --installed | grep -qx $linux ||
  die "the notices need the Linux standard library: rustup target add $linux"
if [ $notarize = 1 ]; then
  security find-identity -v -p codesigning | grep -qF "\"$identity" ||
    die "no codesigning identity \"$identity\" in the keychain (VALET_SIGN_IDENTITY)"
  xcrun notarytool history --keychain-profile "$profile" > /dev/null 2>&1 ||
    die "notarytool profile \"$profile\" does not work (VALET_NOTARY_PROFILE); make it with
  xcrun notarytool store-credentials $profile --apple-id <id> --team-id <team>"
fi
local_rustc=$(rustc --version)
image_rustc=$(docker run --rm --platform linux/amd64 "$image" rustc --version) ||
  die "cannot run $image"
[ "$image_rustc" = "$local_rustc" ] ||
  die "the image has $image_rustc, this machine $local_rustc; pin the matching image"
if [ $mode = check ]; then
  echo "build-dist: ready to build $version"
  exit 0
fi

# --- Build -------------------------------------------------------------------------------

tag=v$version
dist=target/dist/$tag
rm -rf "$dist"
mkdir -p "$dist"

echo "build-dist: notices"
scripts/third-party-notices.py "$dist/THIRD-PARTY-NOTICES.txt"

echo "build-dist: macOS ($mac)"
remap="rustflags = [\"--remap-path-prefix=$HOME=/build\"]"
cargo build --release --locked --target $mac --bin valet --config "target.$mac.$remap"
mac_bin=$dist/macos/valet
mkdir -p "$dist/macos"
cp target/$mac/release/valet "$mac_bin"

echo "build-dist: Linux ($linux), in Docker"
# The source is mounted read-only; the build and the registry live in volumes, so the
# tree stays as it is.
docker run --rm --platform linux/amd64 \
  -v "$PWD":/src:ro -v valet-dist-target:/target -v valet-dist-cargo:/usr/local/cargo/registry \
  -v "$PWD/$dist":/out -w /src -e CARGO_TARGET_DIR=/target "$image" \
  sh -c "apk add --no-cache musl-dev > /dev/null &&
         cargo build --release --locked --target $linux --bin valet &&
         mkdir -p /out/linux && cp /target/$linux/release/valet /out/linux/valet"
linux_bin=$dist/linux/valet
file "$linux_bin" | grep -q 'static' || die "$linux_bin is not statically linked"

# --- Check -------------------------------------------------------------------------------

for bin in "$mac_bin" "$linux_bin"; do
  if LC_ALL=C grep -aqF "$HOME/" "$bin"; then
    die "$bin contains paths under $HOME"
  fi
done
[ "$("$mac_bin" --version)" = "valet $version" ] || die "$mac_bin --version is not 'valet $version'"
linux_says=$(docker run --rm --platform linux/amd64 -v "$PWD/$dist/linux":/v:ro "$image" /v/valet --version)
[ "$linux_says" = "valet $version" ] || die "$linux_bin --version is '$linux_says'"

# --- Sign and notarise the macOS binary --------------------------------------------------

if [ $notarize = 1 ]; then
  echo "build-dist: signing and notarising"
  codesign --force --sign "$identity" --options runtime --timestamp "$mac_bin"
  codesign --verify --strict --verbose=1 "$mac_bin"
  submission=$dist/notarize.zip
  ditto -c -k --keepParent "$mac_bin" "$submission"
  # A bare binary cannot carry a stapled ticket: Gatekeeper looks it up online.
  result=$(xcrun notarytool submit "$submission" --keychain-profile "$profile" --wait \
    --output-format json) || die "notarytool failed: $result"
  rm -f "$submission"
  printf '%s\n' "$result" | grep -q '"status" *: *"Accepted"' ||
    die "notarisation was not accepted: $result
  details: xcrun notarytool log <id> --keychain-profile $profile"
else
  echo "build-dist: not signed or notarised (--no-notarize)"
fi

# --- Pack --------------------------------------------------------------------------------

# No version in the names, so that releases/latest/download/<name> always works and the
# README can link to it without naming a version (D40). The binary tells its version.
pack() { # <platform> <binary>
  name=valet-$1
  mkdir "$dist/$name"
  cp "$2" README.md LICENSE "$dist/THIRD-PARTY-NOTICES.txt" "$dist/$name/"
  COPYFILE_DISABLE=1 tar -czf "$dist/$name.tar.gz" -C "$dist" "$name"
  rm -r "${dist:?}/$name"
}
pack macos-arm64 "$mac_bin"
pack linux-x86_64 "$linux_bin"
rm -r "${dist:?}/macos" "${dist:?}/linux"
(cd "$dist" && shasum -a 256 valet-*.tar.gz THIRD-PARTY-NOTICES.txt > SHA256SUMS)

echo "build-dist: files in $dist/:"
ls -1 "$dist"
