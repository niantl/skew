"""Both versions are the same. Each path misbehaves in one way, for the fault tests."""
import json
import os
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import psycopg


class Handler(BaseHTTPRequestHandler):
    def reply(self, status, body):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def count(self, sql):
        with psycopg.connect(os.environ["DATABASE_URL"], connect_timeout=5) as connection:
            return connection.execute(sql).fetchone()[0]

    def do_POST(self):
        self.reply(201, {"id": self.count("INSERT INTO items DEFAULT VALUES RETURNING id")})

    def do_GET(self):
        if self.path == "/slow":
            time.sleep(6)
        elif self.path == "/hog":
            hog = []
            while True:
                hog.append(bytearray(os.urandom(1024)) * 4096)
        elif self.path == "/exit":
            os._exit(3)
        elif self.path == "/health":
            return self.reply(200, {"status": "ok"})
        self.reply(200, {"items": self.count("SELECT count(*) FROM items")})


ThreadingHTTPServer(("0.0.0.0", 8080), Handler).serve_forever()
