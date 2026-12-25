"""Shared by the Python fixtures. An app is a table of routes, and each route is one SQL statement.

Usage: python app.py <fixture> serve <version>, or python app.py <fixture> migrate <step>
"""
import json
import os
import re
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import psycopg
from psycopg.types.json import set_json_loads

# The database writes the JSON, and it is passed on byte for byte, so 12.50 stays 12.50.
set_json_loads(bytes)


def database():
    return psycopg.connect(os.environ["DATABASE_URL"], connect_timeout=5)


def main(fixtures):
    """fixtures: {name: (versions, steps)}. versions: {"v1": {"GET /things/{id}": (200, sql)}}. The statement returns one JSON value, or no row for a 404.
    Its parameters come from the path and the request body. steps: {"expand": [sql, ...]}."""
    versions, steps = fixtures[sys.argv[1]]
    if sys.argv[2] == "migrate":
        with database() as connection:
            for statement in steps[sys.argv[3]]:
                connection.execute(statement)
        return
    routes = []
    for route, (status, sql) in versions[sys.argv[3]].items():
        method, path = route.split(" ")
        routes.append((method, re.compile(re.sub(r"{(\w+)}", r"(?P<\1>[^/]+)", path)), status, sql))

    class Handler(BaseHTTPRequestHandler):
        def reply(self, status, body):
            data = body if isinstance(body, bytes) else json.dumps(body).encode()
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
