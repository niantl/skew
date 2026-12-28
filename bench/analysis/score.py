#!/usr/bin/env python3
"""Scores saved results by bench/protocol/protocol.md, sections 22.6 and 23.

    python3 bench/analysis/score.py <results folder> [--skew target/release/skew]

Runs no container. The orders come from `skew plan --orders`, everything else from the saved reports.
"""
import argparse
import json
import math
import pathlib
import re
import statistics
import subprocess

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
BUDGETS = [10, 25, 50]
COMPARISON, INVARIANT = "BEHAVIORAL_DIVERGENCE", "INVARIANT_VIOLATION"


def key(run):
    return (run["outcome"], run["schedule"])


def detections(report):
    """For each way of looking, the schedules that show a confirmed failure."""
    found = {COMPARISON: set(), INVARIANT: set()}
    confirmed = [(g["finding"]["class"], g["finding"]["identity"]) for g in report["confirmed"]]
    for run in report["runs"]:
        if not run["valid"]:
            continue
        for f in run["findings"]:
            if f["class"] in found and (f["class"], f["identity"]) in confirmed:
                found[f["class"]].add(key(run))
    return found


def serves(schedule, version):
    """Whether this version answers every request while both run."""
    both, mine = False, True
    for word in schedule.split():
        if word.startswith("!"):
            both = (both or word == "!start_v2") and word != "!stop_v1"
        elif both and not word.endswith(f"@{version}"):
            mine = False
    return mine


def counts_as_control(report):
    """The coverage rule of 23.2: stable references, and at least 95% of the runs valid."""
    runs = report["schedules"]
    notes = [g["finding"].get("note") or "" for g in report["other"]]
    unstable = report["blocked"] or report["invalid_reference"] or any(n.startswith("identical reference runs disagree") for n in notes)
    return not unstable and runs["valid"] >= 0.95 * runs["legal"]


def fixture(report, orders):
    found = detections(report)
    shows = found[COMPARISON]
    legal = len(orders["exhaustive"])

    def within(order, percent):
        most = math.ceil(legal * percent / 100)
        return any(tuple(x) in shows for x in order[:most])

    def first(order):
        return next((n for n, x in enumerate(order, 1) if tuple(x) in shows), None)

    fixed = {tuple(x) for x in orders["fixed"].values()}
    every = [tuple(x) for x in orders["exhaustive"]]
    return {
        "exhaustive": bool(shows),
        "schedules_showing_it": len(shows),
        "legal": legal,
        "fixed": bool(shows & fixed),
        "fixed_which": sorted(n for n, x in orders["fixed"].items() if tuple(x) in shows),
        "invariants": bool(found[INVARIANT]),
        "fixed_invariants": bool(found[INVARIANT] & fixed),
        "v1_until_stopped": any(k in shows and serves(k[1], "v1") for k in every),
        "v2_once_available": any(k in shows and serves(k[1], "v2") for k in every),
        "systematic": [within(orders["systematic"], b) for b in BUDGETS],
        "random": {seed: [within(o, b) for b in BUDGETS] for seed, o in orders["random"].items()},
        "first_systematic": first(orders["systematic"]),
        "first_exhaustive": first(orders["exhaustive"]),
        "first_random_median": statistics.median(x) if None not in (x := [first(o) for o in orders["random"].values()]) else None,
    }


def exploration(fixtures):
    """Part two of threshold 5, over the defects that exhaustive exploration detects."""
    seen = [f for f in fixtures if f["exhaustive"]]
    if not seen:
        return {"n": 0, "pass": False}
    systematic = [sum(f["systematic"][b] for f in seen) for b in range(3)]
    seeds = {s: [sum(f["random"][s][b] for f in seen) for b in range(3)] for s in seen[0]["random"]}
    medians = [statistics.median(d[b] for d in seeds.values()) for b in range(3)]
    area = sum(systematic) / (3 * len(seen))
    random_area = statistics.median(sum(d) / (3 * len(seen)) for d in seeds.values())
    passed = area >= random_area and all(systematic[b] >= medians[b] - 1 for b in range(3))
    return {
        "n": len(seen),
        "D_systematic": systematic,
        "D_random_median": medians,
        "A_systematic": round(area, 4),
        "A_random_median": round(random_area, 4),
        "pass": passed,
    }


def interval(hits, n):
    """Exact 95% interval of Clopper and Pearson, by bisection."""

    def tail(p, low, high):
        return sum(math.comb(n, k) * p**k * (1 - p) ** (n - k) for k in range(low, high + 1))

    def solve(test):
        low, high = 0.0, 1.0
        for _ in range(60):
            middle = (low + high) / 2
            low, high = (middle, high) if test(middle) else (low, middle)
        return round(low, 3)

    lower = 0.0 if hits == 0 else solve(lambda p: tail(p, hits, n) < 0.025)
    upper = 1.0 if hits == n else solve(lambda p: tail(p, 0, hits) > 0.025)
    return [lower, upper]


def decide(t):
    """Section 23.3, in its order. t maps a threshold to 'go', 'provisional' or 'fail'."""
    bad = {k for k, v in t.items() if v == "fail"}
    if "1" in bad or {"4", "5"} <= bad:
        return "STOP"
    if "2" in bad:
        return "STOP, or one fix and one new sealed set"
    if bad & {"3", "4", "5", "6", "7a", "7b"}:
        return "PIVOT"
    if "provisional" in (t["6"], t["7a"], t["7b"]):
        return "PROVISIONAL GO"
    return "GO"


def load(folder, skew):
    for file in sorted(folder.glob("*.json")):
        report = json.loads(file.read_text())
        path = REPO / report["fixture"]["scenario"]
        kinds = {json.dumps(r["run"]) for r in report["invalid_runs"]}
        report["invalid_reference"] = any(not k.startswith('{"schedule"') for k in kinds)
        base = re.sub(r"\.(faulty|corrected)$", "", path.stem)
        text = path.with_name(f"{base}.expected.md")
        text = (text if text.exists() else path.with_name("expected.md")).read_text()
        mechanism = re.search(r"\*\*Mechanism:\*\* (.+?)\.", text)
        orders = json.loads(subprocess.run([skew, "plan", "--orders", str(path)], check=True, capture_output=True, text=True).stdout)
        parts = path.relative_to(REPO / "fixtures").parts
        yield {
            "name": file.stem,
            "set": parts[0] if parts[0] in ("historical", "pilot") else "planted" if path.stem.endswith("faulty") or path.stem == "faulty" else "control",
            "mechanism": mechanism[1] if mechanism else None,
            "exit_code": report["exit_code"],
            "result": report["result"],
            "counts": counts_as_control(report),
            "blocked": report["blocked"],
            "schedules": report["schedules"],
            "seconds": report["seconds"]["total"],
            **fixture(report, orders),
        }


def only_skew(rows, baselines):
    """Threshold 4: defects that Skew detects and that neither the baseline tool nor an invariant does.

    Only a clear "not_detected" is a miss of the tool. A tool error or a missing result is listed as undecided.
    """
    missed, undecided = [], []
    for r in rows:
        if r["set"] not in ("planted", "historical") or not r["exhaustive"] or r["invariants"]:
            continue
        name = r["name"].removeprefix("planted.").removeprefix("historical.").removesuffix(".faulty")
        answer = baselines.get(name)
        if answer == "not_detected":
            missed.append(r["name"])
        elif answer != "detected":
            undecided.append(r["name"])
    return {"missed_by_others": missed, "undecided": undecided}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=pathlib.Path)
    parser.add_argument("--skew", default=str(REPO / "target/release/skew"))
    args = parser.parse_args()
    rows = list(load(args.folder.resolve(), args.skew))
    of = lambda kind: [r for r in rows if r["set"] == kind]
    summary = {}
    for kind in ("planted", "historical"):
        mine = of(kind)
        columns = ["exhaustive", "fixed", "invariants", "fixed_invariants", "v1_until_stopped", "v2_once_available"]
        summary[kind] = {"n": len(mine), **{c: sum(r[c] for r in mine) for c in columns}}
        if mine:
            summary[kind]["interval"] = interval(summary[kind]["exhaustive"], len(mine))
    controls = of("control")
    summary["control"] = {
        "n": len(controls),
        "counted": sum(r["counts"] for r in controls),
        "with_divergence": [r["name"] for r in controls if r["exhaustive"] or r["invariants"]],
        "uncounted": [r["name"] for r in controls if not r["counts"]],
    }
    summary["exploration"] = exploration(of("planted") + of("historical"))
    summary["missed_by_fixed"] = [r["name"] for r in rows if r["set"] != "control" and r["exhaustive"] and not r["fixed"]]
    answers = [json.loads(p.read_text()) for p in (REPO / "bench/results/baselines").glob("*.faulty/result.json")]
    summary["threshold_4"] = only_skew(rows, {a["fixture"]: a["outcome"] for a in answers})
    print(json.dumps({"summary": summary, "fixtures": rows}, indent=1))


if __name__ == "__main__":
    main()
