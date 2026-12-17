"""Loopback-only integration tests. Generate a throwaway test CA for each run."""

import contextlib
import http.client
import json
from pathlib import Path
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from unittest.mock import patch

import intake

SAMPLE = Path(__file__).with_name("example.json").read_bytes()


def certificates(folder):
    config = folder / "cert.conf"
    config.write_text("""[req]
prompt = no
distinguished_name = dn
[dn]
CN = Loopback fixture
[ca]
basicConstraints = critical,CA:true
keyUsage = critical,keyCertSign,cRLSign
[server]
basicConstraints = critical,CA:false
subjectAltName = IP:127.0.0.1
extendedKeyUsage = serverAuth
""")

    def openssl(line):
        subprocess.run(["openssl", *line.split()], cwd=folder, check=True, capture_output=True)

    openssl("req -config cert.conf -new -x509 -extensions ca -nodes -days 1 -newkey rsa:2048 -keyout ca.key -out ca.pem")
    config.write_text(config.read_text().replace("Loopback fixture","Loopback server"))
    openssl("req -config cert.conf -new -nodes -newkey rsa:2048 -keyout tls.key -out tls.csr")
    openssl("x509 -req -in tls.csr -extfile cert.conf -extensions server -CA ca.pem -CAkey ca.key -CAcreateserial -days 1 -out tls.pem")


def server(folder):
    return intake.Server(("127.0.0.1", 0), intake.Store(folder / "db"),
                         folder / "tls.pem", folder / "tls.key")


class IntakeTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.folder.cleanup)
        cls.root = Path(cls.folder.name)
        certificates(cls.root)
        cls.tls = ssl.create_default_context(cafile=str(cls.root / "ca.pem"))

    def setUp(self):
        self.server = server(self.root)
        thread = threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": .025})
        thread.start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(thread.join)
        self.addCleanup(self.server.shutdown)
        self.store = self.server.store
        self.code = self.store.issue()

    def call(self, method, data=None, code=None, route=intake.ROUTE):
        conn = http.client.HTTPSConnection(*self.server.server_address, context=self.tls, timeout=3)
        with contextlib.closing(conn):
            conn.request(method, route, data, {"Authorization": f"Bearer {code or self.code}",
                                               "Content-Type": "application/json"})
            res = conn.getresponse()
            body = res.read()
            return res.status, json.loads(body)["reference"] if body else None

    def test_exact_bytes_private_retries_and_deletion(self):
        self.assertEqual(self.call("POST", SAMPLE, "0"*64)[0], 403)
        status, ref = self.call("POST", SAMPLE)
        self.assertEqual(status, 201)
        self.assertEqual(self.store.read(ref), SAMPLE)
        self.assertEqual(self.call("POST", SAMPLE), (200, ref))
        self.assertEqual(self.call("POST", SAMPLE + b" ")[0], 409)
        self.assertEqual(self.call("GET")[0], 501)
        self.assertEqual(self.call("DELETE", code="f"*64)[0], 404)
        self.assertEqual(self.store.read(ref), SAMPLE)
        self.assertEqual(self.call("DELETE")[0], 204)
        self.assertIsNone(self.store.read(ref))
        self.assertEqual(self.call("POST", SAMPLE)[0], 403)
        self.assertNotIn(self.code.encode(), self.store.db.read_bytes())

    def test_no_private_strings_malformed_or_oversized_payloads(self):
        for body in [
            b"{",
            b"{}",
            b'{"revision":"secret",' + SAMPLE[1:],
            SAMPLE.replace(b'"dev"', b'"alice@example.org"'),
            SAMPLE.replace(b'"DS1.boot"', b'"/Users/alice"'),
            SAMPLE.replace(b'"transfer_game"', b'"123456"'),
            SAMPLE.replace(b"60000", b"false"),
            json.dumps(dict(json.loads(SAMPLE), user_description="PIN 123456")).encode(),
        ]:
            self.assertEqual(self.call("POST", body)[0], 422)
        self.assertEqual(self.call("POST", b"X"*(intake.MAX_BYTES+1))[0], 413)
        self.assertEqual(self.call("POST", SAMPLE)[0], 201)

    def test_expiry_and_storage_limit(self):
        status, ref = self.call("POST", SAMPLE)
        self.assertEqual(status, 201)
        unused = self.store.issue()
        tomorrow = time.time() + intake.DAY + 1
        with patch.object(intake, "MAX_SLOTS", 1):
            with self.assertRaises(ValueError):
                self.store.issue()
        with patch.object(time, "time", return_value=tomorrow):
            self.assertEqual(self.store.submit(intake.digest(unused), SAMPLE)[0], 403)
            self.assertEqual(self.store.read(ref), SAMPLE)
        with patch.object(time, "time", return_value=tomorrow + intake.RETENTION):
            self.store.purge()
            self.assertIsNone(self.store.read(ref))

    def test_rate_limit(self):
        with patch.object(time, "monotonic", return_value=12345):
            for _ in range(12):
                self.assertEqual(self.call("POST", b"{}")[0], 422)
            with self.assertRaises((OSError, http.client.HTTPException)):
                self.call("POST", SAMPLE)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--fixture":
        # Used by the Rust client test. Credentials stay in the local test pipe.
        directory = Path(sys.argv[2])
        certificates(directory)
        with server(directory) as fixture:
            print(fixture.server_port, fixture.store.issue(), flush=True)
            fixture.serve_forever()
    else:
        unittest.main()
