#!/usr/bin/env python3
"""Offline staging checks. Uses mock trust tools and synthetic files only."""
import argparse
import hashlib
import importlib.util
import json
import os
import plistlib
import stat
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("stage", Path(__file__).with_name("stage-release.py"))
stage = importlib.util.module_from_spec(spec)
spec.loader.exec_module(stage)
PUBLIC = "a5" * 32
ORIGIN = "https://updates.example.invalid"
TEAM = "TEST123456"


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.key = self.root / "fixture.key"
        self.key.write_bytes(b"synthetic fixture only")
        self.key.chmod(0o600)
        env = patch.dict(os.environ, {
            "AURA_APPLE_TEAM": TEAM, "AURA_RELEASE_PUBLIC_KEY": PUBLIC, "AURA_RELEASE_ORIGIN": ORIGIN,
            "AURA_RELEASE_SIGNING_KEY": str(self.key), "OPENSSL": "/mock/openssl",
        }, clear=True)
        env.start()
        self.addCleanup(env.stop)
        self.settings = stage.config()
        self.args = argparse.Namespace(channel="stable", generation=3, package=self.package("2.0.0"),
                                       previous=None, out=self.root / "feed")
        self.calls = []
        self.failure = None
        fake = patch.object(stage, "run", self.tool)
        fake.start()
        self.addCleanup(fake.stop)

    def tool(self, argv, message, *, data=None):
        self.calls.append(argv)
        self.assertNotIn(str(self.key), map(str, argv))
        if self.failure in argv:
            raise stage.Invalid(message)
        if argv[0] == "/mock/openssl":
            if "-verify" in argv:
                self.assertEqual(data, stage.ED25519 + bytes.fromhex(PUBLIC))
                content = Path(argv[argv.index("-in") + 1]).read_bytes()
                signature = Path(argv[argv.index("-sigfile") + 1]).read_bytes()
                self.assertEqual(signature, hashlib.sha512(content).digest())
                return b""
            self.assertEqual(data, self.key.read_bytes())
            if argv[1] == "pkey":
                return stage.ED25519 + bytes.fromhex(PUBLIC)
            self.assertIn("-sign", argv)
            return hashlib.sha512(Path(argv[argv.index("-in") + 1]).read_bytes()).digest()
        if argv[0] == "/usr/bin/codesign":
            self.assertTrue(argv[argv.index("-R") + 1].startswith("=anchor apple generic"))
            self.assertIn(TEAM, argv[argv.index("-R") + 1])
            self.assertIn(stage.BUNDLE_ID, argv[argv.index("-R") + 1])
        return b""

    def package(self, value, extra=None, **change):
        dest = self.root / f'fixture-{len(list(self.root.iterdir()))}.zip'
        info = dict(CFBundleIdentifier=stage.BUNDLE_ID, CFBundleExecutable="aura-lens",
                    CFBundleName=stage.PRODUCT, CFBundlePackageType="APPL",
                    CFBundleShortVersionString=value, AuraReleaseOrigin=ORIGIN, AuraReleasePublicKey=PUBLIC)
        info.update(change)
        with zipfile.ZipFile(dest, "w") as archive:
            archive.writestr(stage.APP + "/Contents/Info.plist", plistlib.dumps(info))
            exe = zipfile.ZipInfo(stage.APP + "/Contents/MacOS/aura-lens")
            exe.external_attr = (stat.S_IFREG | 0o755) << 16
            archive.writestr(exe, b"synthetic application")
            if extra:
                archive.writestr(extra, b"extra")
        return dest

    def rejected(self):
        with self.assertRaises((stage.Invalid, OSError, zipfile.BadZipFile)):
            stage.stage(self.args, self.settings)
        self.assertFalse((self.args.out / self.args.channel / str(self.args.generation)).exists())

    def test_channels_and_signed_rollback(self):
        self.args.previous = self.package("1.12.3")
        for channel in stage.CHANNELS:
            self.args.channel = channel
            folder = stage.stage(self.args, self.settings)
            self.assertEqual(folder, self.args.out / channel / "3" / "macos-arm64")
            raw = (folder / "manifest.json").read_bytes()
            feed = json.loads(raw)
            self.assertEqual(feed["channel"], channel)
            self.assertEqual(feed["generation"], 3)
            self.assertEqual(feed["target"], "macos-arm64")
            self.assertEqual(feed["product"], "Aura Lens")
            self.assertEqual(feed["expires"] - feed["issued"], 14 * 86400)
            self.assertEqual((folder / "manifest.sig").read_bytes(), hashlib.sha512(raw).digest())
            self.assertEqual(len(list(folder.iterdir())), 4)
            for role, src in (("release", self.args.package), ("rollback", self.args.previous)):
                record = feed[role]
                data = src.read_bytes()
                self.assertEqual(record["bytes"], len(data))
                self.assertEqual(record["sha256"], hashlib.sha256(data).hexdigest())
                self.assertEqual((folder / f'Aura-Lens-{record["version"]}-macOS-arm64.zip').read_bytes(), data)
        self.assertEqual(sum(call[0] == "/usr/bin/codesign" for call in self.calls), 4)

    def test_no_overwrite_replay_or_overflow(self):
        folder = stage.stage(self.args, self.settings)
        raw = (folder / "manifest.json").read_bytes()
        self.assertIsNone(json.loads(raw)["rollback"])
        for generation in (0, -1, 2, 3, 2**64):
            self.args.generation = generation
            with self.assertRaises(stage.Invalid):
                stage.stage(self.args, self.settings)
        self.assertEqual((folder / "manifest.json").read_bytes(), raw)

    def test_rollback_requires_distinct_older_verified_app(self):
        for v in ("2.0.0", "2.0.1", "12.0.0", "1.0", "01.2.3", "4294967296.0.0"):
            self.args.previous = self.package(v)
            self.rejected()
        self.args.previous = self.package("1.2.3", AuraReleasePublicKey="00" * 32)
        self.rejected()
        self.assertFalse(any("-sign" in call for call in self.calls))

    def test_untrusted_or_wrong_app(self):
        for change in (dict(CFBundleIdentifier="dev.tau.auralens.dev"),
                       dict(CFBundleExecutable="../../bin/other"), dict(CFBundleName="Other"),
                       dict(AuraReleaseOrigin="https://unrelated.invalid")):
            self.args.package = self.package("2.0.0", **change)
            self.rejected()
        self.assertEqual(self.calls, [])

    def test_path_traversal_alias_links_and_unexpected_roots(self):
        link = zipfile.ZipInfo(stage.APP + "/Contents/link")
        link.external_attr = (stat.S_IFLNK | 0o777) << 16
        for extra in ("../escape", "/absolute", "Other.app/file", stage.APP + "/Contents/../x",
                      stage.APP + "/Contents/x\\y", stage.APP + "/Contents/info.plist", link):
            self.args.package = self.package("2.0.0", extra)
            self.rejected()
        self.assertEqual(self.calls, [])

    def test_bounded_input_and_expansion(self):
        with patch.object(stage, "LIMIT", 4):
            self.rejected()
        with zipfile.ZipFile(self.args.package) as archive:
            archive.infolist()[0].file_size = 513 << 20
            with self.assertRaises(stage.Invalid):
                stage.unpack(archive, self.root)

    def test_rejects_archive_wrappers_and_trailing_data(self):
        data = self.args.package.read_bytes()
        for changed in (b"prefix" + data, data + b"suffix", data[:100]):
            self.args.package.write_bytes(changed)
            self.rejected()
        self.assertEqual(self.calls, [])

    def test_links_and_private_key_permissions(self):
        link = self.root / "link"
        link.symlink_to(self.args.package)
        original = self.args.package
        self.args.package = link
        self.rejected()
        self.args.package = original
        self.key.chmod(0o644)
        self.rejected()
        os.environ["AURA_RELEASE_SIGNING_KEY"] = str(link)
        self.rejected()
        self.assertFalse(any("-sign" in call for call in self.calls))

    def test_public_key_mismatch(self):
        self.settings = TEAM, "b5" * 32, ORIGIN
        self.args.package = self.package("2.0.0", AuraReleasePublicKey=self.settings[1])
        self.rejected()
        self.assertFalse(any("-sign" in call for call in self.calls))

    def test_trust_signing_and_verification_fail_closed(self):
        for failed in ("/usr/bin/codesign", "/usr/bin/lipo", "stapler", "/usr/sbin/spctl", "-sign", "-verify"):
            self.failure = failed
            self.rejected()

    def test_public_build_configuration(self):
        for key, value in (("AURA_APPLE_TEAM", "short"), ("AURA_RELEASE_PUBLIC_KEY", "00" * 32),
                           ("AURA_RELEASE_PUBLIC_KEY", "invalid"), ("AURA_RELEASE_ORIGIN", "http://insecure"),
                           ("AURA_RELEASE_ORIGIN", "https://name:password@untrusted.invalid"),
                           ("AURA_RELEASE_ORIGIN", ORIGIN + "/path"), ("AURA_RELEASE_ORIGIN", ORIGIN + "?x=y")):
            with patch.dict(os.environ, {key: value}), self.assertRaises(stage.Invalid):
                stage.config()


if __name__ == "__main__":
    unittest.main()
