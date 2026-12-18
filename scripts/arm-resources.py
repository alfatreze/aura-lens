#!/usr/bin/env python3
"""Lock explicit, reviewed ARM builds for Tauri. Normal builds only verify."""
import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
PACKS = ROOT / "packs"
MANIFEST = PACKS / "PROVENANCE.json"
AURA = Path(os.environ.get("AURA_DIR", ROOT.parent / "aura")).resolve()
LITE = Path(os.environ.get("AURA_LITE_DIR", ROOT.parent / "aura-lite")).resolve()
CORE = Path(os.environ.get("AURA_CORE_DIR", ROOT.parent / "aura-core")).resolve()
BRIDGE = "AURA_TWL_BRIDGE.nds"
BRIDGE_NOTICE = "packs/notices/Aura-TWL-Bridge.txt"
BRIDGE_SOURCES = {
    "LNH-team/pico-loader": "ad2055669b1d5e115d9261c83dc7be3e09a5f2b6",
    "Gericom/libtwl": "55ffbc9e45b27d44cfee4404caac5fda19d4b8cc",
}
FILES = {
    "Aura.3dsx": (AURA, "Aura.3dsx"),
    "Aura.cia": (AURA, "Aura.cia"),
    "Aura.aup": (AURA, "Aura.aup"),
    BRIDGE: (AURA, "twl-bridge/" + BRIDGE),
    "AuraProbe.nds": (AURA, "ds-probe/AuraProbe.nds"),
    "LAUNCHER.nds": (LITE, "LAUNCHER.nds"),
}

def revision(repo):
    def git(*args):
        return subprocess.check_output(["git", "-C", repo, *args], text=True).strip()
    return git("rev-parse", "HEAD") + ("-dirty" if git("status", "--porcelain") else "")

def read_binary(path):
    if path.is_symlink() or not path.is_file() or not 512 <= path.stat().st_size <= 16 << 20:
        raise SystemExit(f"Missing, linked or invalid ARM binary: {path}")
    return path.read_bytes()

def bridge_provenance(compare):
    path = ROOT / BRIDGE_NOTICE
    if path.is_symlink() or not path.is_file():
        raise SystemExit("Missing or linked TWL bridge notice")
    notice = path.read_bytes()
    if not all(name.encode() in notice and sha.encode() in notice
               for name, sha in BRIDGE_SOURCES.items()):
        raise SystemExit("Missing TWL bridge upstream revision in notice")
    if compare:
        source = AURA / "twl-bridge/chainloader"
        build = (source / "rebuild.sh").read_text()
        if notice != (source / "NOTICES.txt").read_bytes() or not all(
            sha in build for sha in BRIDGE_SOURCES.values()
        ):
            raise SystemExit("TWL bridge source revisions or notice differ from Aura")
    return {
        "license": "Apache-2.0 AND Zlib",
        "vendorSources": BRIDGE_SOURCES,
        "modifications": "Modified pico-loader v1.7.1 for console SD only. See Aura twl-bridge/chainloader.",
        "noticeFile": BRIDGE_NOTICE,
        "noticeSha256": hashlib.sha256(notice).hexdigest(),
    }

def check_update_identity(data):
    # The desktop compares the live receiver with these constants before sending.
    # Catch a stale UI even in a checkout without the sibling ARM sources.
    source = (ROOT / "ui/src/lib/auraUpdate.ts").read_text()
    build = int.from_bytes(data[16:18], "little")
    version = data[54:86].split(b"\0", 1)[0].decode("ascii")
    if (data[:8] != b"AURADEV1" or not build or not version
            or not re.search(rf"export const auraBuild\s*=\s*{build}\s*;", source)
            or not re.search(rf"export const auraVersion\s*=\s*['\"]{re.escape(version)}['\"]\s*;", source)):
        raise SystemExit("Lens version or build disagrees with the Aura update header")


def refresh(manifest):
    rows = [r for r in manifest["embeddedBinaries"] if not r["path"].startswith("ds/")]
    core = revision(CORE)
    builds = {}
    for name, (repo, relative) in FILES.items():
        data = read_binary(repo / relative)
        builds[name] = data
        project = "aura-lite" if repo == LITE else "aura"
        rows.append({
            "id": name.lower().replace(".", "_"), "name": name, "path": f"ds/{name}",
            "sha256": hashlib.sha256(data).hexdigest(), "sizeBytes": len(data),
            "origin": f"{project}/{relative}", "sourceRevision": revision(repo),
            "coreRevision": core if name != "AuraProbe.nds" else None,
            "modifications": "First-party build, copied byte for byte",
            "license": "Apache-2.0", "linkage": "embedded-binary",
            "noticeFile": "NOTICE", "noticeRequirement": "Include NOTICE and notices directory",
            "gplSourceObligation": "none", "sourceOffer": None,
            "provenanceStatus": "verified-open-source",
        })
        if name == BRIDGE:
            rows[-1].update(bridge_provenance(True))
    check_update_identity(builds["Aura.aup"])
    if builds["Aura.aup"][512:] != builds["Aura.cia"]:
        raise SystemExit("DEV update package does not match the CIA")
    subprocess.run(["python3", AURA/"updater/package.py", "--verify"],cwd=AURA,check=True)
    for name, data in builds.items():
        path = PACKS / "ds" / name
        if path.is_symlink():
            raise SystemExit(f"Refusing linked resource: {path}")
        if not path.exists() or path.read_bytes() != data:
            path.write_bytes(data)
    # Keep unrelated provenance entries in their original formatting.
    raw = MANIFEST.read_text()
    first = raw.index('[', raw.index('"embeddedBinaries"'))
    end = raw.rindex(']', first, raw.index('"externalDownloads"')) + 1
    MANIFEST.write_text(raw[:first] + json.dumps(rows, indent=2).replace("\n", "\n  ") + raw[end:])
    manifest["embeddedBinaries"] = rows

def check(manifest, args):
    entries = manifest["embeddedBinaries"]
    if len({r["path"] for r in entries}) != len(entries):
        raise SystemExit("Duplicate embedded binary")
    if args.release:
        for entry in entries:
            if entry["provenanceStatus"] != "verified-open-source" or not entry["license"].strip():
                raise SystemExit(f"Unverified embedded binary: {entry['path']}")
        blocked = [r for r in manifest["externalDownloads"] if r["provenanceStatus"] == "review-required"]
        if any(not entry.get("artifactIds") for entry in blocked):
            raise SystemExit("Missing download IDs for a review-required package")
        print(f"Automatic download blocked for {len(blocked)} review-required groups")
    rows = {r["path"]:r for r in entries if r["path"].startswith("ds/")}
    if set(rows) != {"ds/"+name for name in FILES}:
        raise SystemExit("Incorrect ARM inventory")
    for mode in ("tauri.conf.json", "tauri.dev.conf.json"):
        files = json.loads((ROOT / "src-tauri" / mode).read_text())["bundle"]["resources"]
        for path in [*rows, "PROVENANCE.json"]:
            if files.get("../packs/" + path) != path:
                raise SystemExit(f"{mode} must bundle {path}")
        if files.get("../NOTICE") != "NOTICE" or files.get("../packs/notices/") != "notices/":
            raise SystemExit(f"Missing notices in {mode}")
    if args.bundle:
        if args.bundle.parent.name == "Contents":
            executable = (args.bundle.parent / "MacOS" / "aura-lens").read_bytes()
            if any(os.fsencode(prefix) in executable for prefix in (ROOT, Path.home())):
                raise SystemExit("Local paths found in packaged executable")
        for path in ["NOTICE", "LICENSE", "packs/PROVENANCE.json",
                     *(str(p.relative_to(ROOT)) for p in (PACKS / "notices").iterdir())]:
            if (ROOT / path).read_bytes() != (args.bundle / path.removeprefix("packs/")).read_bytes():
                raise SystemExit(f"Packaged text differs: {path}")
    for path, row in rows.items():
        name = Path(path).name
        if name == BRIDGE:
            expected = bridge_provenance(args.compare)
            if any(row.get(k) != v for k, v in expected.items()):
                raise SystemExit("TWL bridge provenance or notice mismatch")
        data = read_binary(PACKS / path)
        if name == "Aura.aup":
            check_update_identity(data)
            if data[512:] != read_binary(PACKS / "ds/Aura.cia"):
                raise SystemExit("Packaged update payload differs from the installer")
        if len(data) != row["sizeBytes"] or hashlib.sha256(data).hexdigest() != row["sha256"]:
            raise SystemExit(f"Unexpected bytes in {path}")
        if args.bundle and read_binary(args.bundle / path) != data:
            raise SystemExit(f"Packaged resource differs: {path}")
        if args.compare:
            repo, relative = FILES[Path(path).name]
            if read_binary(repo / relative) != data or row["sourceRevision"] != revision(repo) or (
                row.get("coreRevision") and row["coreRevision"] != revision(CORE)
            ):
                raise SystemExit(f"Source differs for {path}. Review changes and run scripts/arm-resources.py --refresh.")
        required = ["sourceRevision"]
        if name != "AuraProbe.nds":
            required.append("coreRevision")
        for field in required:
            rev = row.get(field) or ""
            if not re.fullmatch(r"[a-f0-9]{40}(-dirty)?", rev):
                raise SystemExit(f"Missing or invalid {field} for {path}")
            if args.release and rev.endswith("-dirty"):
                raise SystemExit(f"Release blocked by dirty source for {path}")
        if Path(path).name not in (ROOT / "NOTICE").read_text():
            raise SystemExit(f"Missing attribution for {path}")
        print(path, row["sha256"][:12], row["sourceRevision"][:12], "dirty" if row["sourceRevision"].endswith("-dirty") else "clean")

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--refresh", action="store_true", help="Replace the tracked binaries and manifest from reviewed builds")
    parser.add_argument("--bundle", type=Path, help="Compare the packaged Contents/Resources")
    parser.add_argument("--compare", action="store_true", help="Compare local sibling builds with locked files")
    parser.add_argument("--release", action="store_true", help="Require clean ARM sources")
    options = parser.parse_args()
    inventory = json.loads(MANIFEST.read_text())
    if options.refresh:
        refresh(inventory)
    check(inventory, options)
