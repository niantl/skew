#!/usr/bin/env python3
"""Reruns a random 10% of the schedules of saved results and compares the findings (protocol 23.4, offline evaluation).

    python3 bench/rerun_sample.py <results folder> [name ...]

Writes <results folder>/rerun/<name>.json and never overwrites one.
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


def main():
    folder = pathlib.Path(sys.argv[1]).resolve()
    (folder / "rerun").mkdir(exist_ok=True)
    for file in sorted(folder.glob("*.json")):
        target = folder / "rerun" / file.name
        if target.exists() or (sys.argv[2:] and file.stem not in sys.argv[2:]):
            continue
        saved = json.loads(file.read_text())
        some = str(math.ceil(saved["schedules"]["legal"] / 10))
        command = [str(REPO / "target/release/skew"), "check", saved["fixture"]["scenario"]]
        command += ["--order", "random", "--seed", SEED, "--max-schedules", some, "--no-attribution"]
        output = subprocess.run(command, cwd=REPO, capture_output=True, text=True)
        report = re.search(r"^full report: (.+)$", output.stdout, re.M)
        if not report:
            print(f"{file.stem}: NO REPORT\n{output.stderr[-1000:]}")
            continue
        again = json.loads((REPO / report[1]).read_text())
        different = compare(saved, again)
        target.write_text(json.dumps({"seed": SEED, "rerun": len(again["runs"]), "different": different, "runs": again["runs"]}, indent=1))
        print(f"{file.stem}: {len(again['runs'])} of {saved['schedules']['legal']} run again, {len(different)} different", flush=True)


if __name__ == "__main__":
    main()
