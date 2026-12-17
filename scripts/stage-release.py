#!/usr/bin/env python3
"""Verify notarized Lens packages and stage an Ed25519-signed channel locally."""
import argparse
import fcntl
import hashlib
import json
import os
import plistlib
import re
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import time
import zipfile
from pathlib import Path
from urllib.parse import urlsplit
from xml.parsers.expat import ExpatError
from zlib import error as BadDeflate

APP = "Aura Lens.app"
TARGET = "macos-arm64"
PRODUCT = "Aura Lens"
BUNDLE_ID = "dev.tau.auralens"
LIMIT = 128 << 20
CHANNELS = ("stable", "experimental")
ED25519 = bytes.fromhex("302a300506032b6570032100")


class Invalid(Exception):
    """Only fixed, non-sensitive operator messages may be displayed."""


def require(condition, message):
    if not condition:
        raise Invalid(message)


def config():
    team = os.getenv("AURA_APPLE_TEAM", "")
    require(re.fullmatch(r"[A-Z0-9]{10}", team), "Set the ten-character AURA_APPLE_TEAM.")
    public = os.getenv("AURA_RELEASE_PUBLIC_KEY", "")
    require(re.fullmatch(r"[0-9a-f]{64}", public) and int(public, 16),
            "Set AURA_RELEASE_PUBLIC_KEY to the lowercase hex Ed25519 public key.")
    origin = os.getenv("AURA_RELEASE_ORIGIN", "")
    url = urlsplit(origin)
    require(url.hostname and re.fullmatch(r"[a-z0-9.-]+", url.hostname)
            and all(re.fullmatch(r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?", s)
                    for s in url.hostname.split("."))
            and (url.port is None or url.port > 0)
            and origin == "https://" + url.hostname + (f":{url.port}" if url.port else ""),
            "Set AURA_RELEASE_ORIGIN to an HTTPS origin without credentials, path or trailing slash.")
    return team, public, origin


def run(argv, message, *, data=None):
    # Never echo command lines, environment, key paths or external diagnostics.
    proc = subprocess.run(argv, input=data, capture_output=True, timeout=120,
                          stdin=subprocess.DEVNULL if data is None else None,
                          env={"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "LC_ALL": "C"})
    require(proc.returncode == 0, message)
    return proc.stdout


def read_file(path, limit, private=False):
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as file:
        meta = os.fstat(file.fileno())
        require(stat.S_ISREG(meta.st_mode) and 0 < meta.st_size <= limit,
                "Invalid local file or file size.")
        if private:
            require(meta.st_uid == os.geteuid() and meta.st_nlink == 1 and not meta.st_mode & 0o077,
                    "Use an private signing key owned only by the operator (mode 0600).")
        data = file.read(limit + 1)
        require(len(data) == meta.st_size, "Local file changed while reading.")
        return data


def version(value):
    require(isinstance(value, str) and re.fullmatch(r"(?:0|[1-9][0-9]{0,9})(?:\.(?:0|[1-9][0-9]{0,9})){2}", value),
            "Use a canonical major.minor.patch version.")
    parts = tuple(map(int, value.split(".")))
    require(max(parts) < 2**32, "Version component too large.")
    return parts


def check_archive_header(data):
    # Bound central-directory allocation before zipfile builds its entry list.
    require(len(data) >= 22 and data.startswith(b"PK\x03\x04"), "Not a release archive.")
    magic, disk, first, count, total, size, offset, comment = struct.unpack_from("<4s4H2LH", data, len(data) - 22)
    require(magic == b"PK\x05\x06" and not disk and not first and not comment
            and 0 < count == total <= 4096 and size <= 4 << 20 and offset + size == len(data) - 22,
            "Unsupported or oversized ZIP directory.")


def unpack(archive, root):
    # Only the regular files and directories produced by the release build.
    # Do not let an external archiver interpret links or alternate path fields.
    entries = archive.infolist()
    require(0 < len(entries) <= 4096 and sum(e.file_size for e in entries) <= 512 << 20,
            "Release has too many files or is too large when expanded.")
    seen = set()
    for entry in entries:
        name = entry.filename
        rel = name.removesuffix("/")
        parts = rel.split("/")
        mode = entry.external_attr >> 16
        expected = stat.S_IFDIR if entry.is_dir() else stat.S_IFREG
        require(name == entry.orig_filename and len(name) <= 512 and len(parts) <= 24
                and parts[0] == APP and (len(parts) == 1 or parts[1] == "Contents")
                and all(re.fullmatch(r"[a-zA-Z0-9_@+.-][a-zA-Z0-9_@+. -]*", part)
                        and not part.startswith(".") and not part.endswith((".", " ")) for part in parts)
                and rel.lower() not in seen and not entry.flag_bits & 1
                and entry.compress_type in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED)
                and stat.S_IFMT(mode) in (0, expected) and not mode & 0o7000
                and not (entry.is_dir() and entry.file_size),
                "Unsafe release entry, unexpected root, link or duplicate path.")
        extra = entry.extra
        while extra:
            size = int.from_bytes(extra[2:4], "little")
            require(extra[:2] in (b"UX", b"UT", b"ux") and len(extra) >= 4 + size,
                    "Unsupported ZIP metadata.")
            extra = extra[4 + size:]
        seen.add(rel.lower())
    for entry in entries:
        dst = root / entry.filename
        if entry.is_dir():
            dst.mkdir(parents=True, exist_ok=True)
            continue
        dst.parent.mkdir(parents=True, exist_ok=True)
        with archive.open(entry) as reader, dst.open("xb") as writer:
            shutil.copyfileobj(reader, writer)
        require(dst.stat().st_size == entry.file_size, "Incomplete archive entry.")
        dst.chmod(0o755 if entry.external_attr >> 16 & 0o111 else 0o644)
    return root / APP


def check_trust(app, team):
    requirement = (f'=anchor apple generic and identifier "{BUNDLE_ID}" '
                   f'and certificate leaf[subject.OU] = "{team}" '
                   'and certificate leaf[field.1.2.840.113635.100.6.1.13] exists')
    run(["/usr/bin/codesign", "--verify", "--deep", "--strict", "-R", requirement, app],
        "The package does not match the Developer ID publisher.")
    run(["/usr/bin/lipo", "-verify_arch", "arm64", app / "Contents/MacOS/aura-lens"],
        "The package lacks an Apple Silicon executable.")
    run(["/usr/bin/xcrun", "stapler", "validate", app], "Missing or invalid notarization ticket.")
    run(["/usr/sbin/spctl", "--assess", "--type", "execute", app], "Gatekeeper rejected the package.")


def artifact(src, folder, settings):
    team, public, origin = settings
    data = read_file(src, LIMIT)
    check_archive_header(data)
    copy = folder / "checked.zip"
    copy.write_bytes(data)
    with tempfile.TemporaryDirectory() as tmp, zipfile.ZipFile(copy) as archive:
        app = unpack(archive, Path(tmp))
        info = plistlib.loads(read_file(app / "Contents/Info.plist", 1 << 20))
        require(isinstance(info, dict) and info.get("CFBundleIdentifier") == BUNDLE_ID
                and info.get("CFBundleExecutable") == "aura-lens"
                and info.get("CFBundleName") == PRODUCT and info.get("CFBundlePackageType") == "APPL"
                and info.get("AuraReleaseOrigin") == origin and info.get("AuraReleasePublicKey") == public,
                "Wrong application or signed release configuration.")
        value = info.get("CFBundleShortVersionString")
        version(value)
        require(os.access(app / "Contents/MacOS/aura-lens", os.X_OK), "Missing executable.")
        check_trust(app, team)
    dest = folder / f"Aura-Lens-{value}-macOS-arm64.zip"
    require(not dest.exists(), "Duplicate release version.")
    copy.rename(dest)
    return {"version": value, "sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)}


def sign(folder, public):
    key_path = os.getenv("AURA_RELEASE_SIGNING_KEY", "")
    require(Path(key_path).is_absolute(), "Set AURA_RELEASE_SIGNING_KEY to an absolute private file path.")
    openssl = os.getenv("OPENSSL") or shutil.which("openssl")
    require(openssl and Path(openssl).is_absolute(), "Provide an absolute path to OpenSSL 3.")
    key = read_file(key_path, 16384, private=True)
    der = run([openssl, "pkey", "-in", "/dev/stdin", "-pubout", "-outform", "DER"],
              "Cannot load the signing key with OpenSSL 3.", data=key)
    require(der == ED25519 + bytes.fromhex(public), "Signing key does not match the public key.")
    manifest = folder / "manifest.json"
    signature = run([openssl, "pkeyutl", "-sign", "-inkey", "/dev/stdin", "-rawin", "-in", manifest],
                    "Ed25519 signing failed.", data=key)
    require(len(signature) == 64, "Invalid Ed25519 signature size.")
    sig = folder / "manifest.sig"
    sig.write_bytes(signature)
    run([openssl, "pkeyutl", "-verify", "-pubin", "-keyform", "DER", "-inkey", "/dev/stdin",
         "-rawin", "-in", manifest, "-sigfile", sig], "Signature verification failed.", data=der)


def stage(args, settings):
    require(0 < args.generation < 2**64, "Generation must be a positive unsigned 64-bit integer.")
    out = args.out
    out.mkdir(mode=0o700, parents=True, exist_ok=True)
    channel = out / args.channel
    require(not out.is_symlink(), "Use a dedicated staging directory.")
    channel.mkdir(mode=0o700, exist_ok=True)
    fd = os.open(channel, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        meta = os.fstat(fd)
        require(meta.st_uid == os.geteuid() and not meta.st_mode & 0o022,
                "Use an operator-owned channel directory without shared write access.")
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        for previous in channel.iterdir():
            if previous.name.isdecimal():
                require(not previous.is_symlink() and previous.is_dir() and int(previous.name) < args.generation,
                        "Never reuse or decrease a channel generation.")
        dest = channel / str(args.generation)
        with tempfile.TemporaryDirectory(dir=channel) as tmp:
            folder = Path(tmp) / TARGET
            folder.mkdir(mode=0o700)
            new = artifact(args.package, folder, settings)
            old = artifact(args.previous, folder, settings) if args.previous else None
            if old:
                require(version(old["version"]) < version(new["version"]) and old["sha256"] != new["sha256"],
                        "Rollback must be a distinct older release.")
            now = int(time.time())
            manifest = dict(product=PRODUCT, target=TARGET, channel=args.channel, generation=args.generation,
                            issued=now, expires=now + 14 * 86400, release=new, rollback=old)
            (folder / "manifest.json").write_text(json.dumps(manifest, sort_keys=True, indent=2) + "\n")
            sign(folder, settings[1])
            dest.mkdir(mode=0o700)  # Atomic reservation, never overwrite another operator's work.
            folder.rename(dest / TARGET)
            return dest / TARGET
    finally:
        os.close(fd)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="channel", required=True)
    sub.add_parser("check-config", help="Validate public build configuration without signing.")
    sub.add_parser("verify", help="Validate a notarized ZIP without signing.").add_argument("package", type=Path)
    for channel in CHANNELS:
        mode = sub.add_parser(channel)
        mode.add_argument("generation", type=int)
        mode.add_argument("package", type=Path)
        mode.add_argument("--previous", type=Path)
        mode.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    settings = config()
    if args.channel == "check-config":
        print("Public release configuration validated.")
    elif args.channel == "verify":
        with tempfile.TemporaryDirectory() as tmp:
            result = artifact(args.package, Path(tmp), settings)
        print("Verified", result["version"], result["sha256"])
    else:
        print("Verified and signed locally in", stage(args, settings), "without uploading.")


if __name__ == "__main__":
    try:
        main()
    except Invalid as exc:
        sys.exit(str(exc))
    except (OSError, ValueError, EOFError, ExpatError, BadDeflate, subprocess.SubprocessError,
            zipfile.BadZipFile, plistlib.InvalidFileException):
        sys.exit("Staging stopped. Check local files, permissions, archive format and release tools.")
