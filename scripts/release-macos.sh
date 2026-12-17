#!/bin/bash
# Run only on a trusted macOS signing runner with its keychain preconfigured.
set -euo pipefail
cd -P "$(dirname "$0")/.."
source scripts/reproducible-build.sh
: "${APPLE_SIGNING_IDENTITY:?Provide a Developer ID Application signing identity}"
: "${NOTARY_PROFILE:?Provide the keychain profile for notarytool}"
[[ "$APPLE_SIGNING_IDENTITY" == "Developer ID Application: "* ]] || exit 1
[[ -z $(git status --porcelain) ]] || { echo "Release requires a clean checkout." >&2; exit 1; }
scripts/arm-resources.py --release
(cd ui && npm ci --no-audit --no-fund)
npm --prefix ui run check
npm --prefix ui test
cargo test --locked --workspace --features tokio/rt-multi-thread
cargo tauri build --ci --bundles app -- --locked
app="target/release/bundle/macos/Aura Lens.app"
zip="target/release/bundle/Aura-Lens-macOS-$(uname -m).zip"
test "$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")" = dev.tau.auralens
scripts/arm-resources.py --release --bundle "$app/Contents/Resources"
codesign --force --sign "$APPLE_SIGNING_IDENTITY" --timestamp --options runtime "$app"
codesign --verify --strict --deep "$app"
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
ditto -c -k --keepParent "$app" "$scratch/submit.zip"
xcrun notarytool submit "$scratch/submit.zip" --keychain-profile "$NOTARY_PROFILE" --wait
xcrun stapler staple "$app"
xcrun stapler validate "$app"
spctl --assess --type execute --verbose=2 "$app"
ditto -c -k --keepParent "$app" "$zip"
unzip -tq "$zip"
