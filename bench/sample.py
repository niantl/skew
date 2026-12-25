#!/usr/bin/env python3
"""Builds the sampling frame of bench/protocol/selection.md, rules 1 and 2, with read-only GitHub searches.

    python3 bench/sample.py

Finished queries are kept in .skew/sample/, so it can continue after an interruption. Writes bench/protocol/frame.csv.
"""
import csv
import hashlib
import json
import pathlib
import subprocess
import time

REPO = pathlib.Path(__file__).resolve().parent.parent
CACHE = REPO / ".skew/sample"
FRAME = REPO / "bench/protocol/frame.csv"
SINCE = "2024-12-25"
LANGUAGES = {"Python", "JavaScript", "TypeScript", "Go", "Ruby", "Java", "PHP"}
FILES = ["docker-compose.yml", "docker-compose.yaml", "compose.yml", "compose.yaml", "docker-compose.dev.yml"]
# GitHub returns at most 1,000 files for one query, so each file name is split by size in bytes.
SIZES = ["<500", "500..900", "901..1500", "1501..2500", "2501..4500", ">4500"]


def api(*args):
    for wait in (0, 60, 60, 120):
        time.sleep(wait)
        done = subprocess.run(["gh", "api", *args], capture_output=True, text=True)
        if done.returncode == 0:
            return json.loads(done.stdout)
    raise SystemExit(f"GitHub refused {args}: {done.stderr[-300:]}")


def search():
    found = set()
    for name in FILES:
        for size in SIZES:
            query = f'"image: postgres" filename:{name} size:{size}'
            file = CACHE / (hashlib.sha256(query.encode()).hexdigest()[:12] + ".json")
            if not file.exists():
                repos, total = set(), 0
                for page in range(1, 11):
                    part = api("-X", "GET", "search/code", "-f", f"q={query}", "-F", "per_page=100", "-F", f"page={page}")
                    total = part["total_count"]
                    repos |= {i["repository"]["full_name"] for i in part["items"] if not i["repository"]["fork"]}
                    time.sleep(6.5)
                    if len(part["items"]) < 100:
                        break
                file.write_text(json.dumps({"query": query, "total": total, "repos": sorted(repos)}))
                print(f"{query}: {total} files, {len(repos)} repositories", flush=True)
            found |= set(json.loads(file.read_text())["repos"])
    return sorted(found)


def describe(names):
    """Rule 1: stars, last push, licence and language."""
    fields = "nameWithOwner stargazerCount pushedAt isArchived licenseInfo{spdxId} primaryLanguage{name}"
    for start in range(0, len(names), 50):
        parts = []
        for n, full in enumerate(names[start : start + 50]):
            owner, name = full.split("/")
            parts.append(f"r{n}: repository(owner: {json.dumps(owner)}, name: {json.dumps(name)}) {{ {fields} }}")
        query = "query { " + " ".join(parts) + " }"
        done = subprocess.run(["gh", "api", "graphql", "-f", f"query={query}"], capture_output=True, text=True)
        # A repository that has vanished gives an error beside the others' data.
        yield from (r for r in (json.loads(done.stdout).get("data") or {}).values() if r)


def main():
    CACHE.mkdir(parents=True, exist_ok=True)
    names = search()
    print(f"{len(names)} repositories")
    rows = []
    for r in describe(names):
        licence = (r["licenseInfo"] or {}).get("spdxId")
        language = (r["primaryLanguage"] or {}).get("name")
        if (
            r["stargazerCount"] >= 100
            and r["pushedAt"] >= SINCE
            and licence not in (None, "NOASSERTION")
            and language in LANGUAGES
        ):
            name = r["nameWithOwner"].lower()
            key = hashlib.sha256(f"skew-protocol-v1:20261225:{name}".encode()).hexdigest()
            rows.append([key, name, r["stargazerCount"], r["pushedAt"][:10], licence, language])
    rows.sort()
    with FRAME.open("x", newline="") as file:
        writer = csv.writer(file)
        writer.writerow(["order_key", "repository", "stars", "last_push", "licence", "language"])
        writer.writerows(rows)
    print(f"{len(rows)} match the rules")


if __name__ == "__main__":
    main()
