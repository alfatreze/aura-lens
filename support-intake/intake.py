"""Private, invitation-only Aura Lens report intake. Python 3.11+, no dependencies."""

import argparse
import contextlib
import hashlib
import http.server
import json
import os
from pathlib import Path
import re
import secrets
import sqlite3
import ssl
import threading
import time

POLICY = json.loads(Path(__file__).with_name("policy.json").read_text())
MAX_BYTES = 64 * 1024
MAX_SLOTS = 1000  # pending invitations and active reports combined
DAY = 86400
RETENTION = 7 * DAY
ROUTE = "/v1/reports"
FORMATS = {
    "version": r"[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}",
    "revision": r"unknown|[0-9a-f]{12}(?:-dirty)?",
    "arm": r"[0-9a-f]{12}(?:-dirty)?@[0-9a-f]{12}",
    "probe": r"D1-[0-3][0-9A-F]{2}-[0-9A-F]{2}",
}


def allows(rule, value):
    """Exact keys. No user description, paths, credentials or other open text."""
    if isinstance(rule, list):
        return value in rule
    if isinstance(rule, dict):
        if "nullable" in rule:
            return value is None or allows(rule["nullable"], value)
        if "max_items" in rule:
            return (isinstance(value, list) and len(value) <= rule["max_items"]
                    and all(allows(rule["item"], v) for v in value))
        return (isinstance(value, dict) and value.keys() == rule.keys()
                and all(allows(v, value[k]) for k, v in rule.items()))
    if rule == "boolean":
        return type(value) is bool
    if rule in ("count", "millis"):
        return type(value) is int and 0 <= value <= (131072 if rule == "count" else 86400000)
    return isinstance(value, str) and re.fullmatch(FORMATS[rule], value) is not None


def unique(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("Repeated key")
    return obj


def valid(data):
    if not 0 < len(data) <= MAX_BYTES:
        return False
    try:
        return allows(POLICY, json.loads(data.decode("utf8"), object_pairs_hook=unique))
    except (ValueError, RecursionError):
        return False


class Store:
    def __init__(self, path):
        path = Path(path)
        path.mkdir(mode=0o700, parents=True, exist_ok=True)
        if (path.is_symlink() or path.stat().st_mode & 0o077
                or path.stat().st_uid != os.getuid()):
            raise ValueError("Use a private directory owned by the service account (0700).")
        self.db = path / "reports.sqlite"
        if self.db.is_symlink():
            raise ValueError("Refusing a linked database.")
        with contextlib.closing(sqlite3.connect(self.db)) as con, con:
            con.execute("""CREATE TABLE IF NOT EXISTS reports (
                digest BLOB PRIMARY KEY, expires INTEGER NOT NULL,
                reference TEXT UNIQUE, body BLOB CHECK(length(body)<=65536)
            )""")

    @contextlib.contextmanager
    def transaction(self):
        with contextlib.closing(sqlite3.connect(self.db, timeout=3)) as con, con:
            con.execute("PRAGMA secure_delete=ON")
            con.execute("PRAGMA max_page_count=24576")
            con.execute("BEGIN IMMEDIATE")
            con.execute("DELETE FROM reports WHERE expires <= ?", (int(time.time()),))
            yield con

    def issue(self):
        token = secrets.token_hex(32)
        with self.transaction() as con:
            if con.execute("SELECT count(*) FROM reports").fetchone()[0] >= MAX_SLOTS:
                raise ValueError("Intake capacity reached.")
            con.execute("INSERT INTO reports(digest,expires) VALUES(?,?)",
                        (digest(token), int(time.time()) + DAY))
        return token

    def submit(self, key, body):
        if not valid(body):
            return 422, None
        with self.transaction() as con:
            row = con.execute("SELECT reference,body FROM reports WHERE digest=?", (key,)).fetchone()
            if row is None:
                return 403, None
            if row[0]:
                # A retry returns the original receipt without extending retention.
                return (200, row[0]) if row[1] == body else (409, None)
            ref = secrets.token_hex(12)
            con.execute("UPDATE reports SET reference=?,body=?,expires=? WHERE digest=?",
                        (ref, body, int(time.time()) + RETENTION, key))
            return 201, ref

    def delete(self, key):
        with self.transaction() as con:
            return con.execute("DELETE FROM reports WHERE digest=? AND body IS NOT NULL",
                               (key,)).rowcount == 1

    def read(self, ref):
        # Local operator only. There is deliberately no report retrieval route.
        with self.transaction() as con:
            row = con.execute("SELECT body FROM reports WHERE reference=?", (ref,)).fetchone()
            return row[0] if row else None

    def purge(self):
        with self.transaction():
            pass


def digest(token):
    return hashlib.sha256(token.encode("ascii")).digest()


class Handler(http.server.BaseHTTPRequestHandler):
    server_version = "Aura"
    sys_version = ""

    def log_message(self, *_):
        pass  # do not log addresses, credentials, request lines or bodies

    def send_error(self, code, *args, **kwargs):
        self.respond(code)

    def respond(self, status, reference=None):
        data = json.dumps({"reference": reference}).encode() if reference else b""
        self.close_connection = True
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Connection", "close")
        self.end_headers()
        if data:
            self.wfile.write(data)

    def handle_report(self):
        if self.path != ROUTE:
            return self.respond(404)
        if (self.headers.get("Transfer-Encoding") or self.headers.get("Content-Encoding")
                or self.headers.get("Origin") or len(self.headers.get_all("Authorization", [])) != 1):
            return self.respond(400)
        auth = re.fullmatch(r"Bearer ([a-f0-9]{64})", self.headers["Authorization"])
        if not auth:
            return self.respond(403)
        key = digest(auth[1])
        lengths = self.headers.get_all("Content-Length", [])
        if self.command == "DELETE":
            if lengths not in ([], ["0"]):
                return self.respond(400)
            return self.respond(204 if self.server.store.delete(key) else 404)
        if self.headers.get_content_type() != "application/json":
            return self.respond(415)
        if len(lengths) != 1 or not re.fullmatch(r"[0-9]{1,7}", lengths[0]):
            return self.respond(411)
        size = int(lengths[0])
        if size == 0 or size > MAX_BYTES:
            return self.respond(413)
        body = self.rfile.read(size)
        if len(body) != size:
            return self.respond(400)
        self.respond(*self.server.store.submit(key, body))

    do_POST = do_DELETE = handle_report


class Server(http.server.ThreadingHTTPServer):
    # Bound simultaneous TLS handshakes and requests. Counts reset every minute.
    def __init__(self, address, store, cert, key):
        self.store = store
        self.tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        self.tls.minimum_version = ssl.TLSVersion.TLSv1_2
        self.tls.load_cert_chain(cert, key)
        self.workers = threading.BoundedSemaphore(8)
        self.minute = None
        self.by_source = {}
        self.total = 0
        super().__init__(address, Handler)

    def service_actions(self):
        minute = int(time.monotonic() // 60)
        if self.minute != minute:
            self.store.purge()
            self.by_source.clear()
            self.total = 0
            self.minute = minute

    def process_request(self, request, client_address):
        self.service_actions()
        address = client_address[0]
        if (self.total >= 120 or self.by_source.get(address, 0) >= 12
                or not self.workers.acquire(blocking=False)):
            return self.shutdown_request(request)
        self.total += 1
        self.by_source[address] = self.by_source.get(address, 0) + 1
        super().process_request(request, client_address)

    def process_request_thread(self, request, client_address):
        try:
            request.settimeout(8)
            with self.tls.wrap_socket(request, server_side=True) as tls:
                super().process_request_thread(tls, client_address)
        except OSError:
            pass
        finally:
            self.workers.release()

    def handle_error(self, request, client_address):
        # No stack traces with request contents or network identifiers.
        print("Intake request failed.", flush=True)


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--store", required=True, type=Path)
    commands = parser.add_subparsers(dest="action", required=True)
    serve = commands.add_parser("serve")
    serve.add_argument("--cert", required=True)
    serve.add_argument("--key", required=True)
    serve.add_argument("--bind", default="127.0.0.1")
    serve.add_argument("--port", type=int, default=9443)
    commands.add_parser("issue")
    commands.add_parser("purge")
    commands.add_parser("show").add_argument("reference")
    args = parser.parse_args()
    store = Store(args.store)
    if args.action == "serve":
        with Server((args.bind, args.port), store, args.cert, args.key) as server:
            server.serve_forever()
    elif args.action == "issue":
        print(store.issue())
    elif args.action == "show":
        report = store.read(args.reference)
        if report is None:
            parser.error("Unknown or expired reference.")
        print(report.decode("utf8"))
    elif args.action == "purge":
        store.purge()


if __name__ == "__main__":
    main()
