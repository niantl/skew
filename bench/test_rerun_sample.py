from rerun_sample import compare, unanswered


def run(schedule, path, valid=True):
    return {"outcome": "complete", "schedule": schedule, "valid": valid, "findings": [{"class": "X", "identity": {"path": path}}]}


saved = {"runs": [run("a", "$.x"), run("b", "$.y"), run("c", "$.z")]}
assert compare(saved, {"runs": [run("b", "$.y"), run("a", "$.x")]}) == []
assert compare(saved, {"runs": [run("b", "$.other")]}) == ["b"]
assert compare(saved, {"runs": [run("c", "$.z", valid=False)]}) == ["c"]
assert unanswered({"runs": []}, 3) == 3
assert unanswered({"runs": [run("a", "$.x"), run("b", "$.y", valid=False)]}, 3) == 2
assert unanswered({"runs": [run("a", "$.x")]}, 1) == 0
print("ok")
