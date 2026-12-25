"""Shared by the Python fixtures. An app is a table of routes, and each route is one SQL statement.

Usage: python app.py serve v1|v2, or python app.py migrate <step>
"""
import json
import os
import re
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import psycopg


def database():
    return psycopg.connect(os.environ["DATABASE_URL"], connect_timeout=5)


def main(versions, steps):
    """versions: {"v1": {"GET /things/{id}": (200, sql)}}. The statement returns one JSON value, or no row for a 404.
    Its parameters come from the path and the request body. steps: {"expand": [sql, ...]}."""
    if sys.argv[1] == "migrate":
        with database() as connection:
            for statement in steps[sys.argv[2]]:
                connection.execute(statement)
        return
    routes = []
    for route, (status, sql) in versions[sys.argv[2]].items():
        method, path = route.split(" ")
        routes.append((method, re.compile(re.sub(r"{(\w+)}", r"(?P<\1>[^/]+)", path)), status, sql))

    class Handler(BaseHTTPRequestHandler):
        def reply(self, status, body):
            data = json.dumps(body).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def answer(self):
            if self.path == "/health":
                return self.reply(200, {"status": "ok"})
            body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or "{}")
            for method, path, status, sql in routes:
                match = path.fullmatch(self.path)
                if match and method == self.command:
                    try:
                        with database() as connection:
                            row = connection.execute(sql, {**body, **match.groupdict()}).fetchone()
                    except psycopg.Error as error:
                        return self.reply(500, {"error": type(error).__name__})
                    if row and row[0] is not None:
                        return self.reply(status, row[0])
            self.reply(404, {"error": "not found"})

        do_GET = do_POST = do_PUT = do_DELETE = answer

        def log_message(self, *args):
            pass

    ThreadingHTTPServer(("0.0.0.0", 8080), Handler).serve_forever()
