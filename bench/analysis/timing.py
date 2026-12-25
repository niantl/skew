#!/usr/bin/env python3
"""Times complete `skew check` commands, from their start to their exit (protocol 23.5).

    python3 bench/analysis/timing.py run <folder> <scenario> --workers 1 2 --repeats 5 [-- more options for skew]
    python3 bench/analysis/timing.py show <folder>

Images must have been built before, so the first run of a scenario is preceded by one short run that isn't counted. Finished runs
are kept, so the command continues after an interruption.
"""
import argparse
import json
import os
import pathlib
import re
import statistics
import subprocess
import sys
import time

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
SKEW = str(REPO / "target/release/skew")


def machine():
    text = pathlib.Path("/proc/meminfo").read_text()
    memory = {k: int(re.search(rf"{k}:\s+(\d+)", text)[1]) // 1024 for k in ("MemTotal", "MemAvailable", "SwapFree")}
    docker = subprocess.run(["docker", "version", "--format", "{{.Server.Version}}"], capture_output=True, text=True).stdout.strip()
    commit = subprocess.run(["git", "-C", str(REPO), "describe", "--always", "--dirty"], capture_output=True, text=True).stdout.strip()
    return {"cpus": os.cpu_count(), "load": os.getloadavg()[0], **memory, "docker": docker, "commit": commit}


def check(scenario, *options):
    before = machine()
    start = time.monotonic()
    done = subprocess.run([SKEW, "check", str(scenario), *options], cwd=REPO, capture_output=True, text=True)
    seconds = time.monotonic() - start
    report = re.search(r"^full report: (.+)$", done.stdout, re.M)
    if not report:
        return {"seconds": seconds, "exit_code": done.returncode, "error": done.stderr[-1500:], "machine": before}
    data = json.loads((REPO / report[1]).read_text())
    keep = ("scenario", "exit_code", "result", "schedules", "stages", "workers", "blocked")
    return {"wall_seconds": seconds, "seconds": data["seconds"], **{k: data[k] for k in keep}, "machine": before}


def main():
    split = sys.argv.index("--") if "--" in sys.argv else len(sys.argv)
    more = sys.argv[split + 1 :]
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["run", "show"])
    parser.add_argument("folder", type=pathlib.Path)
    parser.add_argument("scenario", nargs="?", type=pathlib.Path)
    parser.add_argument("--workers", type=int, nargs="+", default=[1])
    parser.add_argument("--repeats", type=int, default=1)
    args = parser.parse_args(sys.argv[1:split])
    if args.mode == "run":
        args.folder.mkdir(parents=True, exist_ok=True)
        name = args.scenario.resolve().parent.name + "." + args.scenario.stem
        warm = False
        # Worker counts take turns, so that a slow hour doesn't hit only one of them.
        for repeat in range(1, args.repeats + 1):
            for workers in args.workers:
                file = args.folder / f"{name}.w{workers}.{repeat}.json"
                if file.exists():
                    continue
                if not warm:
                    check(args.scenario, "--max-schedules", "1", "--no-attribution")
                    warm = True
                result = check(args.scenario, "--workers", str(workers), *more)
                file.write_text(json.dumps(result, indent=1))
                print(file.name, round(result.get("wall_seconds", 0)), "s", result.get("result"), result.get("error", ""), flush=True)
    groups = {}
    for file in sorted(args.folder.glob("*.json")):
        groups.setdefault(file.name.rsplit(".", 2)[0], []).append(json.loads(file.read_text()))
    for name, runs in groups.items():
        times = sorted(r["wall_seconds"] for r in runs if "wall_seconds" in r)
        if times:
            valid = [r["schedules"]["valid"] / r["schedules"]["legal"] for r in runs if "schedules" in r]
            print(
                f"{name}: {len(times)} runs, median {statistics.median(times) / 60:.1f} min, all "
                f"{[round(t / 60, 1) for t in times]}, least valid {min(valid):.1%}, failed {len(runs) - len(times)}"
            )


if __name__ == "__main__":
    main()
