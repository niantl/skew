"""Starts ackify and does what a signed-in browser does: python wrapper.py serve|migrate

A header `X-Test-User: <email>` becomes a session cookie signed with the test secret, and each write first gets a CSRF token from the same
instance. Ackify keeps these tokens in memory, so it needs a load balancer that keeps a browser on one instance for these two requests.
"""
import base64
import hashlib
import hmac
import http.client
import json
import os
import subprocess
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SECRET = "0123456789abcdef0123456789abcdef"  # only for tests
# The first test key of RFC 8032: private and public half.
SIGNING_KEY = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"


def unsigned(n):
    """An unsigned integer in Go's gob format."""
    if n < 128:
        return bytes([n])
    raw = n.to_bytes((n.bit_length() + 7) // 8, "big")
    return bytes([256 - len(raw)]) + raw


def text(value):
    raw = value.encode()
    return unsigned(len(raw)) + raw


def interface(value):
    """A string inside an interface: type name, type 6 (string, sent as 12), length, a zero byte and the string."""
    inner = b"\x00" + text(value)
    return text("string") + b"\x0c" + unsigned(len(inner)) + inner


def cookie(email):
    """What gorilla/sessions writes: base64(date|base64(gob)|mac), signed over name|date|value."""
    user = json.dumps({"sub": email, "email": email, "name": email.split("@")[0]})
    kind = b"\x0e\xff\x81\x04\x01\x02\xff\x82\x00\x01\x10\x01\x10\x00\x00"  # map[interface{}]interface{}
    values = b"\xff\x82\x00\x01" + interface("user") + interface(user)
    encoded = base64.urlsafe_b64encode(kind + unsigned(len(values)) + values)
    signed = b"%d|%s" % (time.time(), encoded)
    mac = hmac.new(SECRET.encode(), b"ackapp_session|" + signed, hashlib.sha256).digest()
    return "ackapp_session=" + base64.urlsafe_b64encode(signed + b"|" + mac).decode()


def ask(method, path, body=None, headers={}):
    connection = http.client.HTTPConnection("127.0.0.1", 8081, timeout=10)
    try:
        connection.request(method, path, body, headers)
        answer = connection.getresponse()
        return answer.status, answer.getheader("Content-Type"), answer.read()
    finally:
        connection.close()


class Handler(BaseHTTPRequestHandler):
    def handle_one(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0)) or None
        headers = {"Content-Type": "application/json"}
        if self.headers.get("X-Test-User"):
            headers["Cookie"] = cookie(self.headers["X-Test-User"])
        try:
            if self.command != "GET":
                headers["X-CSRF-Token"] = json.loads(ask("GET", "/api/v1/csrf")[2])["data"]["token"]
            status, kind, answer = ask(self.command, self.path, body, headers)
        except OSError:
            self.close_connection = True  # the app doesn't answer, so neither does the wrapper
            return
        self.send_response(status)
        self.send_header("Content-Type", kind or "text/plain")
        self.send_header("Content-Length", str(len(answer)))
        self.end_headers()
        self.wfile.write(answer)

    do_GET = do_POST = do_PUT = do_DELETE = handle_one


def main():
    environment = {
        **os.environ,
        "ACKIFY_DB_DSN": os.environ["DATABASE_URL"] + ("&" if "?" in os.environ["DATABASE_URL"] else "?") + "sslmode=disable",
        "ACKIFY_BASE_URL": "http://ackify.test",
        "ACKIFY_ORGANISATION": "Test",
        "ACKIFY_OAUTH_COOKIE_SECRET": SECRET,
        "ACKIFY_ED25519_PRIVATE_KEY": base64.b64encode(bytes.fromhex(SIGNING_KEY)).decode(),
        "ACKIFY_LISTEN_ADDR": "127.0.0.1:8081",
        "ACKIFY_MAIL_HOST": "127.0.0.1",  # some way to sign in must be on; no mail is sent in the scenario
        "ACKIFY_MAIL_FROM": "noreply@ackify.test",
        "ACKIFY_AUTH_MAGICLINK_ENABLED": "true",
        "ACKIFY_GENERAL_RATE_LIMIT": "10000",
    }
    if sys.argv[1] == "migrate":
        sys.exit(subprocess.run(["/app/migrate", "up"], env=environment).returncode)
    app = subprocess.Popen(["/app/ackify"], env=environment)
    server = ThreadingHTTPServer(("0.0.0.0", 8080), Handler)
    server.timeout = 0.2
    while app.poll() is None:
        server.handle_request()
    sys.exit(app.returncode)


if __name__ == "__main__":
    main()
