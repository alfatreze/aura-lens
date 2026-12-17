#!/bin/bash
# Keep the experimental build alongside the regular Aura Lens installation.
set -euo pipefail
cd -P "$(dirname "$0")/.."
source scripts/reproducible-build.sh
export AURA_DIR="${AURA_DIR:-../aura}"
export AURA_LITE_DIR="${AURA_LITE_DIR:-../aura-lite}"
# The default verifies the portable, reviewed build. Rebuild only on explicit
# request so a clean Lens checkout never consumes arbitrary sibling binaries.
if [[ ${1:-} == --rebuild-arm ]]; then
  shift
  make -C "$AURA_DIR" all-packages
  make -C "$AURA_DIR/twl-bridge"
  make -C "$AURA_DIR/ds-probe"
  make -C "$AURA_LITE_DIR"
  scripts/arm-resources.py --compare
fi
[[ $# == 0 ]] || { echo "Usage: $0 [--rebuild-arm]" >&2; exit 2; }
if [[ -n $(git status --porcelain) ]]; then
  echo 'Developer build includes uncommitted changes. Diagnostics will mark it dirty.' >&2
fi
scripts/arm-resources.py
(cd ui && npm ci --no-audit --no-fund)
cargo tauri build --ci --bundles app --config src-tauri/tauri.dev.conf.json -- --locked
app="target/release/bundle/macos/Aura Lens DEV.app"
archive="target/release/bundle/Aura-Lens-DEV-macOS-$(uname -m).zip"
plist="$app/Contents/Info.plist"
test "$(plutil -extract CFBundleIdentifier raw "$plist")" = dev.tau.auralens.dev
test "$(plutil -extract CFBundleName raw "$plist")" = "Aura Lens DEV"
test -x "$app/Contents/MacOS/$(plutil -extract CFBundleExecutable raw "$plist")"
scripts/arm-resources.py --bundle "$app/Contents/Resources"
cmp src-tauri/icons/dev/icon.icns "$app/Contents/Resources/icon.icns"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
ditto -c -k --keepParent "$app" "$archive"
unzip -tq "$archive"
printf 'Built %s\n' "$archive"
