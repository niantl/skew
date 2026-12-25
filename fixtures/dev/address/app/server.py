"""Shared HTTP code. The versions differ only in the SQL they pass in."""
import json
import os
import re
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import psycopg


def serve(insert, update, select):
    """Each statement returns (id, name, address)."""

    def query(sql, args):
        with psycopg.connect(os.environ["DATABASE_URL"], connect_timeout=5) as connection:
            return connection.execute(sql, args).fetchone()

    class Handler(BaseHTTPRequestHandler):
        def reply(self, status, body):
            data = json.dumps(body).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def customer(self, row, status=200):
            if row is None:
                self.reply(404, {"error": "not found"})
            else:
                self.reply(status, dict(zip(("id", "name", "address"), row)))

        def body(self):
            return json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))))

        def do_GET(self):
            if self.path == "/health":
                return self.reply(200, {"status": "ok"})
            match = re.fullmatch(r"/customers/(\d+)", self.path)
            self.customer(match and query(select, {"id": match[1]}))

        def do_POST(self):
            if self.path != "/customers":
                return self.customer(None)
            self.customer(query(insert, self.body()), 201)

        def do_PUT(self):
            match = re.fullmatch(r"/customers/(\d+)/address", self.path)
            self.customer(match and query(update, {"id": match[1], **self.body()}))

    ThreadingHTTPServer(("0.0.0.0", 8080), Handler).serve_forever()
