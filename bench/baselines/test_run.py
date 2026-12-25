import json
import pathlib
import tempfile

from run import outcome

with tempfile.TemporaryDirectory() as name:
    folder = pathlib.Path(name)
    assert outcome(folder, 1) == "tool_error"  # a crash: no report
    assert outcome(folder, 0) == "tool_error"
    (folder / "report").mkdir()
    for verdict, code, expected in [
        ("SAFE", 0, "not_detected"),
        ("UNSAFE", 1, "detected"),
        ("INCONCLUSIVE", 2, "tool_error"),
        ("SAFE", 1, "tool_error"),
        ("UNSAFE", None, "tool_error"),
    ]:
        (folder / "report/report.json").write_text(json.dumps({"verdict": verdict}))
        assert outcome(folder, code) == expected, (verdict, code)
print("ok")
