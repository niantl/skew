#!/usr/bin/env python3
"""Runs migration-safety-checker on the fixtures.

    python3 bench/baselines/run.py [--out bench/results/baselines] [fixture ...]

Every tool answers detected, not_detected, not_applicable or tool_error. Everything runs in containers with the label
dev.skew.owner=skew-baseline, on a network without access to the internet, and is removed by that label and its own name.
"""
import argparse
import json
import pathlib
import secrets
import subprocess
import time

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
POSTGRES = "postgres:18"
LABEL = "dev.skew.owner=skew-baseline"
IMAGE = "skew-baseline"
PLANTED = ["partial-dual-write", "name-split", "status-default", "late-backfill", "price-units"]
# The services and steps that differ in the corrected twins, as in the scenarios.
FIXED = {
    "partial-dual-write": {"v2": "v2-fixed"},
    "name-split": {"backfill": "backfill-fixed"},
    "status-default": {"expand": "expand-fixed"},
    "late-backfill": {"backfill": "backfill-fixed"},
    "price-units": {"v2": "v2-fixed", "expand": "expand-fixed", "backfill": "backfill-fixed"},
}
HISTORICAL = {"service-templates": ["rename", "cleanup"], "parallel-builds": [], "markdown-cache": []}


EXAMPLE = "known-example"  # the tool's own documented example, to check that it works here


def config(fixture, fixed):
    """The rollout of the scenario, for the tool. The old release may run in every phase before the last clean-up."""
    if fixture == "address":
        folder = "/fixtures/dev/address/app"
        migrate = f"python {folder}/migrate.py"
        serve = {"old": f"python {folder}/v1.py", "new": f"python {folder}/v2.py"}
        phases = ["expand-and-sync" if fixed else "expand", "backfill"]
        fresh = "fresh-v1"
    else:
        folder = "/fixtures/historical/app" if fixture in HISTORICAL else "/fixtures/dev/planted/app"
        changed = FIXED.get(fixture, {}) if fixed else {}
        app = f"python {folder}/app.py {fixture}"
        migrate = f"{app} migrate"
        serve = {"old": f"{app} serve v1", "new": f"{app} serve {changed.get('v2', 'v2')}"}
        phases = [changed.get(p, p) for p in HISTORICAL.get(fixture, ["expand", "backfill"])]
        fresh = "fresh-v1" if phases else "fresh"

    def drive(release, step):
        return f"python /bench/drive.py {fixture} {serve[release]} -- {step}"

    return {
        "name": fixture,
        "baseline": {"run": [f"{migrate} {fresh}", drive("old", "seed")]},
        # Without a migration there is still one state in which both releases run.
        "phases": [{"name": p, "run": [f"{migrate} {p}"], **({"old_may_run": False} if p == "cleanup" else {})} for p in phases]
        or [{"name": "start-new-release", "run": ["true"]}],
        "apps": {r: {s: drive(r, s) for s in ("test", "write", "read")} for r in ("old", "new")},
    }


def docker(*args, **options):
    return subprocess.run(["docker", *args], capture_output=True, text=True, **options)


def outcome(folder, code):
    """A crash of the tool also exits with 1, so the verdict in its report must agree with the code."""
    try:
        verdict = json.loads((folder / "report/report.json").read_text())["verdict"]
    except (OSError, ValueError, KeyError):
        return "tool_error"
    return {(0, "SAFE"): "not_detected", (1, "UNSAFE"): "detected"}.get((code, verdict), "tool_error")


def check(fixture, fixed, out):
    name = f"skew-baseline-{secrets.token_hex(4)}"
    kind = "corrected" if fixed else "faulty"
    folder = out / f"{fixture}.{kind}"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "report/report.json").unlink(missing_ok=True)  # of an interrupted attempt; there is no result.json yet
    file = f"/msc/examples/rename-column/{'safe' if fixed else 'unsafe'}.yml"
    if fixture != EXAMPLE:
        file = "config.yml"
        (folder / file).write_text(json.dumps(config(fixture, fixed), indent=1))
    start = time.monotonic()
    try:
        docker("network", "create", "--internal", "--label", LABEL, name, check=True)
        database = ["run", "--detach", "--name", f"{name}-db", "--label", LABEL, "--network", name, "--network-alias", "db"]
        docker(*database, "--memory", "512m", "--env", "POSTGRES_HOST_AUTH_METHOD=trust", POSTGRES, "-c", "fsync=off", check=True)
        for _ in range(120):
            if docker("exec", f"{name}-db", "pg_isready", "--host", "127.0.0.1", "--username", "postgres").returncode == 0:
                break
            time.sleep(0.5)
        tool = docker(
            "run", "--name", f"{name}-tool", "--label", LABEL, "--network", name, "--memory", "512m",
            "--volume", f"{REPO}/fixtures:/fixtures:ro", "--volume", f"{folder}:/work",
            "--user", f"{subprocess.getoutput('id -u')}:{subprocess.getoutput('id -g')}",
            "--env", "MIGRATION_SAFETY_CHECKER_ADMIN_URL=postgresql://postgres@db:5432/postgres",
            IMAGE, "migration-safety-checker", "check", file, "--out", "/work/report", timeout=1800,
        )
        code, text = tool.returncode, tool.stdout + tool.stderr
    except (subprocess.SubprocessError, OSError) as error:
        code, text = None, f"{error}\n{getattr(error, 'stderr', '')}"
    finally:
        docker("container", "rm", "--force", "--volumes", f"{name}-tool", f"{name}-db")
        docker("network", "rm", name)
    (folder / "output.txt").write_text(text)
    result = {"fixture": fixture, "twin": kind, "outcome": outcome(folder, code), "exit_code": code, "seconds": round(time.monotonic() - start)}
    (folder / "result.json").write_text(json.dumps(result, indent=1))
    print(json.dumps(result), flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("fixtures", nargs="*")
    parser.add_argument("--out", type=pathlib.Path, default=REPO / "bench/results/baselines")
    args = parser.parse_args()
    docker("build", "--quiet", "--tag", IMAGE, "--label", LABEL, str(REPO / "bench/baselines"), check=True)
    for fixture in args.fixtures or [EXAMPLE, "address", *PLANTED, *HISTORICAL]:
        for fixed in (False, True) if fixture not in HISTORICAL else (False,):
            if (args.out / f"{fixture}.{'corrected' if fixed else 'faulty'}/result.json").exists():
                print(f"{fixture}: done before")
                continue
            check(fixture, fixed, args.out.resolve())


if __name__ == "__main__":
    main()
