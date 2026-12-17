#!/bin/bash
# Exercise real path checks with disposable macOS bundles and a harmless process.
set -euo pipefail
cd -P "$(dirname "$0")/.."
tmp=$(mktemp -d)
pid=
cleanup() {
  if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
  rm -rf "$tmp"
}
trap cleanup EXIT
mkdir -p "$tmp/scripts" "$tmp/Applications"
cp scripts/install-dev-macos.command "$tmp/scripts/"
cd -P "$tmp"
srcdir="$PWD/target/release/bundle/macos"
name="Aura Lens DEV.app"
mkdir -p "$srcdir/$name/Contents/MacOS"
plutil -create xml1 "$srcdir/$name/Contents/Info.plist"
for pair in 'CFBundleName:Aura Lens DEV' 'CFBundleIdentifier:dev.tau.auralens.dev' 'CFBundleExecutable:aura-lens' 'CFBundlePackageType:APPL'; do
  plutil -insert "${pair%%:*}" -string "${pair#*:}" "$srcdir/$name/Contents/Info.plist"
done
cp /bin/sleep "$srcdir/$name/Contents/MacOS/aura-lens"
codesign --force --sign - "$srcdir/$name"
assert_blocked() {
  if scripts/install-dev-macos.command --dry-run "$1" >check.log 2>&1; then
    echo "Expected a blocked update." >&2; exit 1
  fi
  grep -F "$2" check.log || { cat check.log; exit 1; }
}
assert_blocked "$srcdir/" 'must be separate'
assert_blocked "$srcdir/../macos" 'must be separate'
ln -s "$srcdir" alias
assert_blocked "$PWD/alias/" 'regular Applications directory'
scripts/install-dev-macos.command --dry-run "$PWD/Applications"
ditto "$srcdir/$name" "$PWD/Applications/$name"
scripts/install-dev-macos.command --dry-run "$PWD/Applications"
"$PWD/Applications/$name/Contents/MacOS/aura-lens" 30 &
pid=$!
sleep 0.1
assert_blocked "$PWD/Applications" 'Quit Aura Lens DEV'
