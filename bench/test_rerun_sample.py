from rerun_sample import compare


def run(schedule, path, valid=True):
    return {"outcome": "complete", "schedule": schedule, "valid": valid, "findings": [{"class": "X", "identity": {"path": path}}]}


saved = {"runs": [run("a", "$.x"), run("b", "$.y"), run("c", "$.z")]}
assert compare(saved, {"runs": [run("b", "$.y"), run("a", "$.x")]}) == []
assert compare(saved, {"runs": [run("b", "$.other")]}) == ["b"]
assert compare(saved, {"runs": [run("c", "$.z", valid=False)]}) == ["c"]
print("ok")
