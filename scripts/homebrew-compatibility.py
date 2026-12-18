#!/usr/bin/env python3
"""Verify the bundled policy or append reviewed release hashes using the offline DEV signer."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
POLICY = ROOT / "crates/aura-lens-ops/src/homebrew/compatibility"
DATA, SIG = POLICY / "rules.json", POLICY / "rules.sig"
DOMAIN = b"aura.lens.homebrew.v1\n"
RESERVED = ("ds/Aura.3dsx", "ds/Aura.cia", "ds/LAUNCHER.nds", "ds/AURA_TWL_BRIDGE.nds",
            "ds/AuraProbe.nds", "lumen/LUMEN_SWITCHER.nds")


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def verify(data, signature):
    require(len(signature) == 256 and 0 < len(data) <= 512 * 1024, "Invalid compatibility policy size")
    with tempfile.TemporaryDirectory() as tmp:
        pub = Path(tmp) / "public.pem"
        sig = Path(tmp) / "signature"
        sig.write_bytes(signature)
        subprocess.run(["openssl", "rsa", "-RSAPublicKey_in", "-inform", "DER", "-in",
                        POLICY / "dev-public.der", "-pubout", "-out", pub], check=True)
        subprocess.run(["openssl", "dgst", "-sha256", "-verify", pub, "-signature", sig],
                       input=DOMAIN + data, check=True)


def bundled():
    metadata = json.loads((ROOT / "packs/PROVENANCE.json").read_bytes())
    for path in RESERVED:
        p = ROOT / "packs" / path
        require(not p.is_symlink() and p.is_file(), f"Missing or linked resource {path}")
        digest = hashlib.sha256(p.read_bytes()).hexdigest()
        require([e["sha256"] for e in metadata["embeddedBinaries"] if e["path"] == path] == [digest],
                f"Check locked provenance for {path}")
        yield {"file": p.name, "sha256": digest}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--verify", action="store_true")
    mode.add_argument("--refresh-bundled", action="store_true")
    mode.add_argument("--add-release", type=Path, metavar="REVIEWED_BINARY")
    parser.add_argument("--key", type=Path)
    parser.add_argument("--repo")
    parser.add_argument("--tag")
    parser.add_argument("--target", choices=["3ds", "old", "new", "ds", "dsi"])
    args = parser.parse_args()
    previous = DATA.read_bytes()
    verify(previous, SIG.read_bytes())
    policy = json.loads(previous)
    require(policy["schema"] == 1, "Unsupported policy schema")
    if args.verify:
        for record in bundled():
            require(record in policy["dedicated"], f"Missing dedicated route for {record['file']}")
        print(f"Verified {len(policy['releases'])} community and {len(policy['dedicated'])} dedicated hashes")
        return
    require(args.key and args.key.is_file() and not args.key.is_symlink()
            and args.key.stat().st_mode & 0o077 == 0, "Provide a private signing key with mode 0600")
    if args.refresh_bundled:
        for record in bundled():
            if record not in policy["dedicated"]:
                require(all(e["sha256"] != record["sha256"] for e in policy["dedicated"] + policy["releases"]),
                        "The bundled hash is already assigned to a different file")
                policy["dedicated"].append(record)
    else:
        p = args.add_release
        require(p.is_file() and not p.is_symlink() and 0 < p.stat().st_size <= 128 << 20,
                "Invalid release file")
        require(args.repo and args.tag and args.repo.count("/") == 1 and
                all(re.fullmatch(r"[a-zA-Z0-9_-][a-zA-Z0-9._-]{0,109}", s) and not s.endswith(".")
                    for s in [*args.repo.split("/"), args.tag, p.name]), "Invalid repository, tag or filename")
        require(".." not in p.name and not re.fullmatch(r"CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9]",
                                                         p.name.split(".")[0].upper()) and
                p.name.lower() not in ("boot.3dsx", "boot.nds", "aura.3dsx", "aura.cia",
                                       "sysupdater.3dsx", "sysupdater.cia"),
                "Reserved or unsupported release filename")
        require(p.suffix in (".3dsx", ".cia", ".nds") and args.target and
                (p.suffix == ".nds") == (args.target in ("ds", "dsi")), "Check the file and target family")
        sha = hashlib.sha256(p.read_bytes()).hexdigest()
        require(all(e["sha256"] != sha for e in policy["dedicated"] + policy["releases"]),
                "A rule already exists for these bytes")
        require(all((e["repo"].lower(), e["tag"], e["file"].lower()) !=
                    (args.repo.lower(), args.tag, p.name.lower()) for e in policy["releases"]),
                "A release pin already exists. Review the upstream change separately.")
        policy["releases"].append({"repo": args.repo, "tag": args.tag, "file": p.name,
                                   "sha256": sha, "target": args.target})
    data = (json.dumps(policy, indent=2) + "\n").encode()
    if data == previous:
        print("Already current")
        return
    signature = subprocess.check_output(["openssl", "dgst", "-sha256", "-sign", args.key],
                                        input=DOMAIN + data)
    verify(data, signature)
    with tempfile.TemporaryDirectory(dir=POLICY) as tmp:
        for path, content in ((DATA, data), (SIG, signature)):
            staged = Path(tmp) / path.name
            staged.write_bytes(content)
            staged.replace(path)


if __name__ == "__main__":
    main()
