#!/bin/bash
# Install an already-built, signed Aura Lens DEV bundle. No Finder or sudo.
set -euo pipefail
cd -P "$(dirname "$0")/.."
dry=false
if [[ ${1:-} == --dry-run ]]; then dry=true; shift; fi
[[ $# -le 1 ]] || { echo "Usage: $0 [--dry-run] [destination directory]" >&2; exit 2; }
name="Aura Lens DEV.app"
srcdir=$(cd -P target/release/bundle/macos && pwd -P)
src="$srcdir/$name"
requested="${1:-/Applications}"
# Reject a linked destination even when the caller supplied a trailing slash.
while [[ "$requested" != / && "$requested" == */ ]]; do requested=${requested%/}; done
[[ -d "$requested" && ! -L "$requested" ]] || { echo "Choose a regular Applications directory." >&2; exit 1; }
destdir=$(cd -P "$requested" && pwd -P)
dest="$destdir/$name"
if [[ "$destdir" == / || "$destdir" == "$srcdir" || "$destdir" == "$src" || "$destdir" == "$src/"* || "$src" == "$dest/"* ]]; then
  echo "Source and destination must be separate." >&2
  exit 1
fi
require_closed() {
  # lsof matches the open executable itself, including alternate path spellings.
  # Exit 1 and no diagnostic means that there were no matching processes.
  local running rc=0
  running=$(/usr/sbin/lsof -t "$dest/Contents/MacOS/aura-lens" 2>&1) || rc=$?
  if [[ "$rc" == 0 ]]; then
    echo "Quit Aura Lens DEV before installing an update." >&2
    exit 1
  fi
  if [[ "$rc" != 1 || -n "$running" ]]; then
    echo "Unable to check whether Aura Lens DEV is running." >&2
    exit 1
  fi
}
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
  require_closed
  if cmp -s "$src/Contents/MacOS/aura-lens" "$dest/Contents/MacOS/aura-lens" && diff -qr "$src" "$dest" >/dev/null && codesign --verify --deep --strict "$dest"; then
    echo "Already installed at $dest"
    exit 0
  fi
fi
if $dry; then
  echo "Verified update destination $dest"
  exit 0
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
  require_closed
  mv "$dest" "$stage/previous"
fi
mv "$stage/incoming" "$dest"
if ! codesign --verify --deep --strict "$dest" || ! cmp "$src/Contents/MacOS/aura-lens" "$dest/Contents/MacOS/aura-lens"; then
  mv "$dest" "$stage/failed"
  exit 1
fi
if [[ -d "$stage/previous" ]]; then rm -rf "$stage/previous"; fi
# Retain the three newest verified installer archives. Leave unfamiliar files alone.
python3 - "$PWD/target" <<'PYTHON'
import sys
import zipfile
from pathlib import Path
archives = []
for folder in Path(sys.argv[1]).glob('previous-dev.??????'):
    item = folder / 'Aura-Lens-DEV.zip'
    if (folder.is_symlink() or not folder.is_dir() or item.is_symlink()
            or not item.is_file() or list(folder.iterdir()) != [item]):
        continue
    try:
        with zipfile.ZipFile(item) as z:
            if 'Aura Lens DEV.app/Contents/Info.plist' in z.namelist() and z.testzip() is None:
                archives.append(item)
    except (OSError, zipfile.BadZipFile):
        continue
for item in sorted(archives, key=lambda a: a.stat().st_mtime, reverse=True)[3:]:
    item.unlink()
    item.parent.rmdir()
PYTHON
echo "Installed and verified $dest"
