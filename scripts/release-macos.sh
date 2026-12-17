#!/bin/bash
# Run only on a trusted macOS signing runner with its keychain preconfigured.
set -euo pipefail
cd -P "$(dirname "$0")/.."
source scripts/reproducible-build.sh
# Feed signing is a separate offline operator action. Never expose its key to
# the package build, npm, Cargo, codesign or the Apple notarization service.
[[ -z ${AURA_RELEASE_SIGNING_KEY+x} ]] || { echo "Remove the feed signing key from the build environment." >&2; exit 1; }
: "${APPLE_SIGNING_IDENTITY:?Provide a Developer ID Application signing identity}"
: "${NOTARY_PROFILE:?Provide the keychain profile for notarytool}"
team_pattern='^Developer ID Application: .+ \(([A-Z0-9]{10})\)$'
[[ "$APPLE_SIGNING_IDENTITY" =~ $team_pattern ]] || { echo "Provide the full Developer ID identity, including team." >&2; exit 1; }
team="${BASH_REMATCH[1]}"
[[ "${AURA_APPLE_TEAM:-$team}" == "$team" ]] || { echo "Apple team mismatch." >&2; exit 1; }
export AURA_APPLE_TEAM="$team"
scripts/stage-release.py check-config
python3 -B scripts/test-stage-release.py
if [[ ${1:-} == --preflight && $# == 1 ]]; then
  echo "Preflight passed. No signing or notarization requested."
  exit 0
fi
[[ $# == 0 && $(uname -m) == arm64 ]] || { echo "Run without arguments on Apple Silicon." >&2; exit 1; }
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
# Bind the compiled feed settings to the Apple-signed bundle so the offline
# operator can verify the same trust configuration on both release packages.
plutil -insert AuraReleaseOrigin -string "$AURA_RELEASE_ORIGIN" "$app/Contents/Info.plist"
plutil -insert AuraReleasePublicKey -string "$AURA_RELEASE_PUBLIC_KEY" "$app/Contents/Info.plist"
codesign --force --sign "$APPLE_SIGNING_IDENTITY" --timestamp --options runtime "$app"
codesign --verify --strict --deep "$app"
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
ditto -c -k --keepParent --norsrc --noextattr "$app" "$scratch/submit.zip"
xcrun notarytool submit "$scratch/submit.zip" --keychain-profile "$NOTARY_PROFILE" --wait
xcrun stapler staple "$app"
xcrun stapler validate "$app"
spctl --assess --type execute --verbose=2 "$app"
ditto -c -k --keepParent --norsrc --noextattr "$app" "$scratch/verified.zip"
scripts/stage-release.py verify "$scratch/verified.zip"
mv -f "$scratch/verified.zip" "$zip"
