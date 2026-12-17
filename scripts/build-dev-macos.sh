#!/bin/bash
# Keep the experimental build alongside the regular Aura Lens installation.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo tauri build --ci --bundles app --config src-tauri/tauri.dev.conf.json
app="target/release/bundle/macos/Aura Lens DEV.app"
archive="target/release/bundle/Aura-Lens-DEV-macOS-$(uname -m).zip"
plist="$app/Contents/Info.plist"
test "$(plutil -extract CFBundleIdentifier raw "$plist")" = dev.tau.auralens.dev
test "$(plutil -extract CFBundleName raw "$plist")" = "Aura Lens DEV"
test -x "$app/Contents/MacOS/$(plutil -extract CFBundleExecutable raw "$plist")"
for bin in Aura.3dsx Aura.cia; do
  cmp "../aura/$bin" "$app/Contents/Resources/ds/$bin"
done
cmp ../aura/ds-probe/AuraProbe.nds "$app/Contents/Resources/ds/AuraProbe.nds"
cmp ../aura/twl-bridge/AURA_TWL_BRIDGE.nds "$app/Contents/Resources/ds/AURA_TWL_BRIDGE.nds"
cmp src-tauri/icons/dev/icon.icns "$app/Contents/Resources/icon.icns"
if ! codesign --verify --deep --strict "$app" >/dev/null 2>&1; then
  codesign --force --sign - "$app"
fi
codesign --verify --deep --strict "$app"
ditto -c -k --keepParent "$app" "$archive"
unzip -tq "$archive"
printf 'Built %s\n' "$archive"
