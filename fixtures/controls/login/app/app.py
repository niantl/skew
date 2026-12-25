"""An app with a login whose sessions live in a cache. Usage: python app.py [migrate]"""
import json
import os
import secrets
import socket
import sys
from http.cookies import SimpleCookie
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import psycopg


def cache(*words):
    """One command in the protocol of Redis."""
    with socket.create_connection(("cache", 6379), timeout=5) as connection:
        connection.sendall(f"*{len(words)}\r\n".encode() + b"".join(f"${len(w)}\r\n{w}\r\n".encode() for w in words))
        lines = connection.makefile("rb")
        head = lines.readline().decode().strip()
        return lines.readline().decode().strip() if head.startswith("$") and head != "$-1" else head


class Handler(BaseHTTPRequestHandler):
    def reply(self, status, body, cookie=None):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        if cookie:
            self.send_header("Set-Cookie", f"session={cookie}; HttpOnly; Path=/")
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path == "/health":
            return self.reply(200, {"status": "ok"})
        session = SimpleCookie(self.headers.get("Cookie", "")).get("session")
        user = cache("GET", f"session:{session.value}") if session else "$-1"
        if user == "$-1":
            return self.reply(401, {"error": "log in first"})
        # The count shows whether the cache was new.
        self.reply(200, {"user": user, "visits": int(cache("INCR", "visits").strip(":"))})

    def do_POST(self):
        session = secrets.token_hex(16)
        cache("SET", f"session:{session}", "ada")
        self.reply(200, {"status": "welcome"}, cookie=session)

    def log_message(self, *args):
        pass


if sys.argv[1:] == ["migrate"]:
    with psycopg.connect(os.environ["DATABASE_URL"], connect_timeout=5) as connection:
        connection.execute("CREATE TABLE IF NOT EXISTS users (name text)")
else:
    ThreadingHTTPServer(("0.0.0.0", 8080), Handler).serve_forever()
