#!/usr/bin/env python3
"""Runs fixtures and keeps their first results.

    python3 bench/run_fixtures.py [--workers N] [--root bench/results] [scenario.yaml ...]

Without a list it runs every planted, control and dev/address scenario, all schedules of each. A result is
never overwritten: a scenario that has one for this commit is skipped, so the command can be repeated after an interruption.
An `expected.md` must be committed, and must be the one that earlier results used.
"""
import argparse
import datetime
import hashlib
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile

REPO = pathlib.Path(__file__).resolve().parent.parent
SETS = [
    "fixtures/dev/address/*.yaml",
    "fixtures/dev/planted/*.yaml",
    "fixtures/controls/changes/*.yaml",
    "fixtures/controls/login/*.yaml",
]


class Refused(Exception):
    pass


def git(*args, repo=REPO):
    return subprocess.run(["git", "-C", str(repo), *args], check=True, capture_output=True, text=True).stdout.strip()


def expected_for(scenario):
    """x.faulty.yaml and x.corrected.yaml share x.expected.md. A folder with one fixture has expected.md."""
    base = re.sub(r"\.(faulty|corrected)$", "", scenario.stem)
    own = scenario.with_name(f"{base}.expected.md")
    return own if own.exists() else scenario.with_name("expected.md")


def check_expected(scenario, results, repo=REPO):
    """Returns the hash of the committed expected.md, or refuses."""
    expected = expected_for(scenario)
    if not expected.exists():
        raise Refused(f"{scenario.name} has no expected.md")
    name = str(expected.relative_to(repo))
    if not git("ls-files", "--", name, repo=repo) or git("status", "--porcelain", "--", name, repo=repo):
        raise Refused(f"{name} is not committed")
    sha = hashlib.sha256(expected.read_bytes()).hexdigest()
    key = str(scenario.relative_to(repo))
    for old in results.glob("*/*.json"):
        meta = json.loads(old.read_text()).get("fixture", {})
        if meta.get("scenario") == key and meta["expected_sha256"] != sha:
            raise Refused(f"{name} has changed since {old}")
    return sha


def save(path, text):
    """Creates the file completely or not at all, and fails if it is there."""
    handle, temporary = tempfile.mkstemp(dir=path.parent)
    with os.fdopen(handle, "w") as file:
        file.write(text)
        file.flush()
        os.fsync(file.fileno())
    try:
        os.link(temporary, path)
    finally:
        os.unlink(temporary)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("scenarios", nargs="*")
    parser.add_argument("--workers", default="2")
    parser.add_argument("--root", default="bench/results")
    parser.add_argument("--skew", default="target/release/skew")
    args = parser.parse_args()
    if git("status", "--porcelain", "--", "src", "Cargo.toml", "Cargo.lock"):
        sys.exit("src/ has changes that are not committed, so a result couldn't name its version")
    # The last change of the engine, so that a commit of documents doesn't start everything again.
    commit = git("log", "-1", "--format=%h", "--", "src", "Cargo.toml", "Cargo.lock")
    results = REPO / args.root
    done = [p for p in results.glob(f"*-{commit}") if p.is_dir()]
    folder = done[0] if done else results / f"{datetime.date.today()}-{commit}"
    chosen = [pathlib.Path(p).resolve() for p in args.scenarios] or [
        p for pattern in SETS for p in sorted(REPO.glob(pattern)) if p.name != "compose.yaml"
    ]
    failed = 0
    for scenario in chosen:
        name = f"{scenario.parent.name}.{scenario.stem}"
        target = folder / f"{name}.json"
        if target.exists():
            print(f"{name}: done before")
            continue
        try:
            sha = check_expected(scenario, results)
        except Refused as why:
            print(f"{name}: REFUSED, {why}")
            failed += 1
            continue
        command = [str(REPO / args.skew), "check", str(scenario), "--workers", args.workers]
        output = subprocess.run(command, cwd=REPO, capture_output=True, text=True)
        report = re.search(r"^full report: (.+)$", output.stdout, re.M)
        if not report:
            # Not saved as a result: there is none. The next call tries again.
            print(f"{name}: NO REPORT, exit code {output.returncode}\n{output.stderr[-2000:]}")
            failed += 1
            continue
        data = json.loads((REPO / report[1]).read_text())
        data["fixture"] = {
            "scenario": str(scenario.relative_to(REPO)),
            "expected_sha256": sha,
            "commit": commit,
            "finished": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
        }
        folder.mkdir(parents=True, exist_ok=True)
        save(folder / f"{name}.txt", output.stdout + output.stderr)
        save(target, json.dumps(data, indent=1))
        runs = data["schedules"]
        print(
            f"{name}: exit code {data['exit_code']}, {data['result']}, {runs['valid']} of {runs['legal']} valid, "
            f"{len(data['confirmed'])} confirmed, {data['seconds']['total']:.0f} s",
            flush=True,
        )
    sys.exit(failed > 0)


if __name__ == "__main__":
    main()
