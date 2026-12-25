"""What a careful tester would check by hand, written from the API descriptions. It uses only HTTP.

    python drive.py <fixture> <command that serves the app> -- seed|write|read|test

`seed` creates two records on the old release. `write` changes the first and creates new ones, and leaves the second alone. `read`
checks every record that must exist. `test` does all of it with one version, as an app's own tests would.
"""
import json
import subprocess
import sys
import time
import urllib.error
import urllib.request

C = "/customers"
O = "/orders"


def person(name, field, value):
    return {"name": name, field: value}


# seed, write: requests with what the answer must contain. read: paths with what the answer must contain, after seed and write.
def customers(field, first, second, changed, new):
    return {
        "seed": [
            ("POST", C, person("Ada Maria Lovelace", field, first), {field: first}),
            ("POST", C, person("Bo Li Berg", field, second), {field: second}),
        ],
        "write": [
            ("PUT", f"{C}/1/{field}", {field: changed}, {field: changed, "name": "Ada Maria Lovelace"}),
            ("POST", C, person("Cy Del Rey", field, new), {field: new, "name": "Cy Del Rey"}),
        ],
        "read": [
            (f"{C}/1", {field: changed, "name": "Ada Maria Lovelace"}),
            (f"{C}/2", {field: second, "name": "Bo Li Berg"}),
            (f"{C}/3", {field: new, "name": "Cy Del Rey"}),
        ],
    }


def orders(field, first, second, changed, new, send_on_create=True):
    def create(item, value):
        return ("POST", O, {"item": item, **({field: value} if send_on_create else {})}, {"item": item, field: value})

    return {
        "seed": [create("lamp", first), create("desk", second)],
        "write": [("PUT", f"{O}/1/{field}", {field: changed}, {field: changed, "item": "lamp"}), create("chair", new)],
        "read": [
            (f"{O}/1", {field: changed, "item": "lamp"}),
            (f"{O}/2", {field: second, "item": "desk"}),
            (f"{O}/3", {field: new, "item": "chair"}),
        ],
    }


CHECKS = {
    "address": customers("address", "1 Old Street", "2 Other Street", "3 New Road", "4 Late Lane"),
    "partial-dual-write": customers("email", "ada@old.test", "bo@old.test", "ada@new.test", "cy@new.test"),
    "name-split": customers("city", "London", "Oslo", "Turin", "Lima"),
    "status-default": orders("status", "pending", "pending", "shipped", "pending", send_on_create=False),
    "late-backfill": orders("note", "at door", "ring twice", "call before", "no hurry"),
    "price-units": orders("price", 12, 7, 15, 30),
    "service-templates": {
        "seed": [("POST", "/admin/templates", {"type": "slack"}, {})],
        "write": [("POST", "/projects", {"name": "one"}, {}), ("POST", "/projects", {"name": "two"}, {})],
        "read": [("/projects/1/services", {"services": ["slack"]}), ("/projects/2/services", {"services": ["slack"]})],
    },
    "parallel-builds": {
        "seed": [("POST", "/builds", {"name": "first", "parallel": 5}, {})],
        "write": [("POST", "/builds", {"name": "rspec", "parallel": 9}, {})],
        "read": [("/builds/1/variables", {"CI_NODE_TOTAL": "5"}), ("/builds/2/variables", {"CI_NODE_TOTAL": "9"})],
    },
    "markdown-cache": {
        "seed": [
            ("POST", "/issues", {"description": "first"}, {}),
            ("POST", "/issues", {"description": "other"}, {}),
        ],
        "write": [("PUT", "/issues/1", {"description": "second"}, {"description_html": ">second<"})],
        "read": [
            ("/issues/1", {"description": "second", "description_html": ">second<"}),
            ("/issues/2", {"description": "other", "description_html": ">other<"}),
        ],
    },
}


def call(method, path, body=None):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(f"http://127.0.0.1:8080{path}", data, {"Content-Type": "application/json"}, method=method)
    try:
        with urllib.request.urlopen(request, timeout=10) as answer:
            return json.loads(answer.read())
    except urllib.error.HTTPError as error:
        return {"status": error.code}


def expect(what, answer, wanted):
    for field, value in wanted.items():
        got = answer.get(field)
        # The HTML of an issue only has to show the text.
        fine = value in str(got) if field == "description_html" else got == value
        assert fine, f"{what}: {field} is {got!r}, not {value!r}"


def main():
    split = sys.argv.index("--")
    fixture, command, step = sys.argv[1], sys.argv[2:split], sys.argv[split + 1]
    checks = CHECKS[fixture]
    server = subprocess.Popen(command)
    try:
        for _ in range(200):
            try:
                call("GET", "/health")
                break
            except OSError:
                assert server.poll() is None, "the app has ended"
                time.sleep(0.05)
        if step == "seed":
            for method, path, body, wanted in checks["seed"]:
                expect(f"{method} {path}", call(method, path, body), wanted)
        if step in ("write", "test"):
            for method, path, body, wanted in checks["write"]:
                expect(f"{method} {path}", call(method, path, body), wanted)
        if step in ("read", "test"):
            for path, wanted in checks["read"]:
                expect(f"GET {path}", call("GET", path), wanted)
    finally:
        server.kill()
        server.wait()


main()
