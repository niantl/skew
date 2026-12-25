"""python3 -m unittest discover -s bench"""
import json
import pathlib
import subprocess
import tempfile
import unittest

import run_fixtures as r


class Expected(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.repo = pathlib.Path(folder.name)
        self.scenario = self.repo / "x.faulty.yaml"
        self.expected = self.repo / "x.expected.md"
        self.results = self.repo / "results"
        self.scenario.write_text("a")
        self.expected.write_text("old value")
        self.git("init", "-q")

    def git(self, *args):
        identity = ["-c", "user.name=test", "-c", "user.email=test@example.test"]
        subprocess.run(["git", "-C", str(self.repo), *identity, *args], check=True, capture_output=True)

    def check(self):
        return r.check_expected(self.scenario, self.results, self.repo)

    def test_only_a_committed_and_unchanged_file_is_accepted(self):
        with self.assertRaisesRegex(r.Refused, "not committed"):
            self.check()
        self.git("add", ".")
        self.git("commit", "-qm", "x")
        sha = self.check()
        # A result exists, then someone changes the expectation, even with a commit.
        (self.results / "day-abc").mkdir(parents=True)
        saved = {"fixture": {"scenario": "x.faulty.yaml", "expected_sha256": sha}}
        (self.results / "day-abc/x.json").write_text(json.dumps(saved))
        self.assertEqual(self.check(), sha)
        self.expected.write_text("what Skew said")
        with self.assertRaisesRegex(r.Refused, "not committed"):
            self.check()
        self.git("commit", "-qam", "y")
        with self.assertRaisesRegex(r.Refused, "changed since"):
            self.check()

    def test_a_result_is_never_overwritten(self):
        file = self.repo / "result.json"
        r.save(file, "first")
        with self.assertRaises(FileExistsError):
            r.save(file, "second")
        self.assertEqual(file.read_text(), "first")
        self.assertEqual(len(list(self.repo.glob("tmp*"))), 0)


if __name__ == "__main__":
    unittest.main()
