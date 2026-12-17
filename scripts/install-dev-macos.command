#!/bin/bash
# Install an already-built, signed Aura Lens DEV bundle. No Finder or sudo.
set -euo pipefail
cd "$(dirname "$0")/.."
name="Aura Lens DEV.app"
src="$PWD/target/release/bundle/macos/$name"
destdir="${1:-/Applications}"
dest="$destdir/$name"
check_identity() {
  test ! -L "$1" && test -d "$1" &&
    test "$(plutil -extract CFBundleIdentifier raw "$1/Contents/Info.plist")" = dev.tau.auralens.dev &&
    test "$(plutil -extract CFBundleName raw "$1/Contents/Info.plist")" = 'Aura Lens DEV' &&
    test -x "$1/Contents/MacOS/aura-lens"
}
check_identity "$src" || { echo 'Build Aura Lens DEV with scripts/build-dev-macos.sh first.' >&2; exit 1; }
codesign --verify --deep --strict "$src"
test -d "$destdir" && test "$destdir" != "/" && test "$destdir" != "$(dirname "$src")" || exit 1
if [[ -e "$dest" || -L "$dest" ]]; then
  check_identity "$dest" || { echo 'Refusing to replace a different application.' >&2; exit 1; }
  if cmp -s "$src/Contents/MacOS/aura-lens" "$dest/Contents/MacOS/aura-lens" && diff -qr "$src" "$dest" >/dev/null && codesign --verify --deep --strict "$dest"; then
    echo "Already installed at $dest"
    exit 0
  fi
fi
stage=$(mktemp -d "$destdir/.aura-lens-update.XXXXXX")
cleanup(){
  if [[ -d "$stage/previous" ]]; then
    if [[ ! -e "$dest" ]]; then
      mv "$stage/previous" "$dest" || return 1
    else
      echo "Previous version preserved at $stage/previous" >&2
      return 1
    fi
  fi
  rm -rf "$stage"
}
trap cleanup EXIT
ditto "$src" "$stage/incoming"
codesign --verify --deep --strict "$stage/incoming"
cmp "$src/Contents/MacOS/aura-lens" "$stage/incoming/Contents/MacOS/aura-lens"
if [[ -d "$dest" ]]; then
  backup=$(mktemp -d "$PWD/target/previous-dev.XXXXXX")
  ditto -c -k --keepParent "$dest" "$backup/Aura-Lens-DEV.zip"
  unzip -tq "$backup/Aura-Lens-DEV.zip"
  mv "$dest" "$stage/previous"
fi
mv "$stage/incoming" "$dest"
if ! codesign --verify --deep --strict "$dest" || ! cmp "$src/Contents/MacOS/aura-lens" "$dest/Contents/MacOS/aura-lens"; then
  mv "$dest" "$stage/failed"
  exit 1
fi
if [[ -d "$stage/previous" ]]; then rm -rf "$stage/previous"; fi
echo "Installed and verified $dest"
