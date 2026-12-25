#!/usr/bin/env python3
"""Facts for rules 3 and 4 of selection.md, for each repository of the frame in its order. A person or an assistant decides.

    python3 bench/facts.py <first> <last>      (1-based positions in frame.csv)
"""
import csv
import json
import pathlib
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

REPO = pathlib.Path(__file__).resolve().parent.parent
CACHE = REPO / ".skew/sample/facts"
MIGRATION = re.compile(r"(^|/)(migrations?|migrate|versions|changelog|drizzle)/(.*/)?[^/]*\d{3,}[^/]*(\.(sql|py|rb|ts|js|php|java|xml|go)|/migration\.sql)$", re.I)
DOWN = re.compile(r"(\.down\.sql|/meta/|test|spec|seed|_snapshot)", re.I)


def api(path):
    done = subprocess.run(["gh", "api", path], capture_output=True, text=True)
    return json.loads(done.stdout) if done.returncode == 0 else None


def facts(name):
    file = CACHE / (name.replace("/", "__") + ".json")
    if file.exists():
        return json.loads(file.read_text())
    info = api(f"repos/{name}") or {}
    tree = api(f"repos/{name}/git/trees/HEAD?recursive=1") or {"tree": [], "truncated": True}
    paths = [t["path"] for t in tree["tree"] if t["type"] == "blob"]
    folders = {}
    for path in paths:
        if MIGRATION.search(path) and not DOWN.search(path):
            stem = re.sub(r"/migration\.sql$", "", path)
            folders.setdefault(stem.rsplit("/", 1)[0], []).append(path)
    biggest = max(folders.items(), key=lambda f: len(f[1]), default=(None, []))
    releases = api(f"repos/{name}/releases?per_page=5") or []
    result = {
        "name": name,
        "about": info.get("description"),
        "truncated": tree.get("truncated"),
        "compose": [p for p in paths if re.search(r"compose[^/]*\.ya?ml$", p)][:4],
        "folder": biggest[0],
        "migrations": len(biggest[1]),
        "newest": sorted(biggest[1])[-1:],
        "releases": [r["tag_name"] for r in releases],
    }
    file.write_text(json.dumps(result))
    return result


CACHE.mkdir(parents=True, exist_ok=True)
rows = list(csv.DictReader((REPO / "bench/protocol/frame.csv").open()))
first, last = int(sys.argv[1]), int(sys.argv[2])
with ThreadPoolExecutor(4) as threads:
    for n, f in enumerate(threads.map(facts, [r["repository"] for r in rows[first - 1 : last]]), first):
        print(n, f["name"], "|", (f["about"] or "")[:90], "|", f["migrations"], f["newest"][:1], "| rel", f["releases"][:2])
