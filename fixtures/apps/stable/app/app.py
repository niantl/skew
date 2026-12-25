"""Notes API. V1 and V2 run this same code, so every schedule must agree with both references."""
import json
import os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import psycopg

requests_seen = 0  # held in memory only: a new container starts again from zero


def query(sql, args=()):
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

    def body(self):
        return json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))))

    def note(self, row, status=200):
        if row is None:
            self.reply(404, {"error": "not found"})
        else:
            self.reply(status, {"id": row[0], "text": row[1]})

    def note_id(self):
        prefix, _, value = self.path.rpartition("/")
        return int(value) if prefix == "/notes" and value.isdigit() else None

    def do_GET(self):
        global requests_seen
        if self.path == "/health":
            self.reply(200, {"status": "ok"})
        elif self.path == "/requests-seen":
            requests_seen += 1
            self.reply(200, {"count": requests_seen})
        else:
            self.note(query("SELECT id, text FROM notes WHERE id = %s", (self.note_id(),)))

    def do_POST(self):
        if self.path != "/notes":
            return self.reply(404, {"error": "not found"})
        self.note(query("INSERT INTO notes (text) VALUES (%s) RETURNING id, text", (self.body()["text"],)), 201)

    def do_PUT(self):
        text = self.body()["text"]
        self.note(query("UPDATE notes SET text = %s WHERE id = %s RETURNING id, text", (text, self.note_id())))


ThreadingHTTPServer(("0.0.0.0", 8080), Handler).serve_forever()
