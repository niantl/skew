#!/usr/bin/env python3
"""Reruns a random 10% of the schedules of saved results and compares the findings (protocol 23.4, offline evaluation).

    python3 bench/rerun_sample.py <results folder> [name ...]

Writes <results folder>/rerun/<name>.json and never overwrites one. If harness failures left schedules without an answer, the next start
tries again and writes <name>.2.json, and so on.
"""
import json
import math
import pathlib
import re
import subprocess
import sys

REPO = pathlib.Path(__file__).resolve().parent.parent
SEED = "101"  # not one of the seeds 1 to 20, which score the random orders


def findings(run):
    return sorted({json.dumps([f["class"], f["identity"]], sort_keys=True) for f in run["findings"]})


def compare(saved, again):
    """The schedules whose result differs. An invalid run counts as different."""
    before = {(r["outcome"], r["schedule"]): r for r in saved["runs"]}
    different = []
    for run in again["runs"]:
        old = before[(run["outcome"], run["schedule"])]
        if not (old["valid"] and run["valid"]) or findings(old) != findings(run):
            different.append(run["schedule"])
    return different


def unanswered(again, wanted):
    """The number of schedules without a valid second run. They say nothing about whether results repeat."""
    return wanted - sum(r["valid"] for r in again["runs"])


def main():
    folder = pathlib.Path(sys.argv[1]).resolve()
    (folder / "rerun").mkdir(exist_ok=True)
    for file in sorted(folder.glob("*.json")):
        if sys.argv[2:] and file.stem not in sys.argv[2:]:
            continue
        saved = json.loads(file.read_text())
        some = math.ceil(saved["schedules"]["legal"] / 10)
        target, attempt = folder / "rerun" / file.name, 1
        while target.exists() and unanswered(json.loads(target.read_text()), some):
            attempt += 1
            target = folder / "rerun" / f"{file.stem}.{attempt}.json"
        if target.exists():
            continue
        command = [str(REPO / "target/release/skew"), "check", saved["fixture"]["scenario"]]
        command += ["--order", "random", "--seed", SEED, "--max-schedules", str(some), "--no-attribution"]
        output = subprocess.run(command, cwd=REPO, capture_output=True, text=True)
        report = re.search(r"^full report: (.+)$", output.stdout, re.M)
        if not report:
            print(f"{file.stem}: NO REPORT\n{output.stderr[-1000:]}")
            continue
        again = json.loads((REPO / report[1]).read_text())
        different = compare(saved, again)
        target.write_text(json.dumps({"seed": SEED, "rerun": len(again["runs"]), "different": different, "runs": again["runs"]}, indent=1))
        missing = unanswered(again, some)
        note = f"INCOMPLETE, {missing} of {some} without a valid run" if missing else f"{some} run again"
        print(f"{file.stem}: {note}, {len(different)} different", flush=True)


if __name__ == "__main__":
    main()
