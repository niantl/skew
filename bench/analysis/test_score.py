"""python3 -m unittest discover -s bench/analysis. The answers were worked out by hand."""
import unittest

import score as s

IDENTITY = {"op": "read", "path": "$.x"}
NAMES = [["complete", f"a@v{1 + n % 2} !start_v2 b@v{1 + n % 2} !stop_v1 c{n}@v2"] for n in range(8)]
ORDERS = {
    "exhaustive": NAMES,
    "systematic": NAMES[::-1],
    "random": {"1": NAMES, "2": NAMES[::-1], "3": NAMES[4:] + NAMES[:4]},
    "fixed": {"FS1": NAMES[0], "FS2": NAMES[5]},
}


def report(showing, confirmed=True, valid=8, blocked=None, kind=s.COMPARISON):
    finding = {"class": kind, "identity": IDENTITY}
    runs = [
        {"outcome": o, "schedule": x, "valid": n < valid, "findings": [finding] if n in showing else []}
        for n, (o, x) in enumerate(NAMES)
    ]
    schedules = {"legal": 8, "valid": valid}
    groups = [{"finding": finding}] if confirmed else []
    return {"runs": runs, "confirmed": groups, "schedules": schedules, "blocked": blocked, "invalid_reference": False, "other": []}


class Score(unittest.TestCase):
    def test_one_fixture(self):
        f = s.fixture(report({6}), ORDERS)
        self.assertEqual((f["exhaustive"], f["fixed"], f["schedules_showing_it"]), (True, False, 1))
        # Budgets of 1, 2 and 4 schedules: number 6 is second in reverse and seventh in order.
        self.assertEqual(f["systematic"], [False, True, True])
        self.assertEqual(f["random"]["1"], [False, False, False])
        self.assertEqual(f["random"]["3"], [False, False, True])
        self.assertEqual((f["first_systematic"], f["first_exhaustive"], f["first_random_median"]), (2, 7, 3))
        self.assertEqual((f["v1_until_stopped"], f["v2_once_available"]), (True, False))
        self.assertTrue(s.fixture(report({5}), ORDERS)["fixed"])

    def test_what_does_not_count(self):
        for r in (report(set()), report({6}, confirmed=False), report({7}, valid=7)):
            f = s.fixture(r, ORDERS)
            self.assertFalse(f["exhaustive"])
            self.assertIsNone(f["first_systematic"])
        f = s.fixture(report({6}, kind=s.INVARIANT), ORDERS)
        self.assertEqual((f["exhaustive"], f["invariants"], f["fixed_invariants"]), (False, True, False))

    def test_only_skew(self):
        row = lambda name, invariants=False, exhaustive=True: {
            "name": f"planted.{name}.faulty", "set": "planted", "exhaustive": exhaustive, "invariants": invariants}
        rows = [row("a"), row("b"), row("c", invariants=True), row("d"), row("e"), row("f", exhaustive=False)]
        tool = {"a": "not_detected", "b": "detected", "c": "not_detected", "d": "tool_error", "f": "not_detected"}
        answer = s.only_skew(rows, tool)
        self.assertEqual(answer, {"missed_by_others": ["planted.a.faulty"], "undecided": ["planted.d.faulty", "planted.e.faulty"]})

    def test_exploration(self):
        # Found at 6 and at 1; the undetected fixture doesn't change N.
        fixtures = [s.fixture(report(x), ORDERS) for x in ({6}, {1}, set())]
        e = s.exploration(fixtures)
        self.assertEqual((e["n"], e["D_systematic"]), (2, [0, 1, 1]))
        # Seed 1: [0,1,1]; seed 2: [0,1,1]; seed 3: [0,0,1].
        self.assertEqual(e["D_random_median"], [0, 1, 1])
        self.assertTrue(e["pass"], "a tie passes")
        self.assertEqual(e["A_systematic"], e["A_random_median"])
        self.assertFalse(s.exploration([fixtures[2]])["pass"])

    def test_controls(self):
        self.assertTrue(s.counts_as_control(report(set())))
        self.assertFalse(s.counts_as_control(report(set(), blocked="instability")))
        self.assertFalse(s.counts_as_control(report(set(), valid=7)))
        notes = {"identical reference runs disagree here; if": False, "seen again in only 0 of 3 reruns of this schedule": True}
        for note, counts in notes.items():
            other = [{"finding": {"class": "INCONCLUSIVE", "note": note}}]
            self.assertEqual(s.counts_as_control({**report(set()), "other": other}), counts)

    def test_intervals_of_the_protocol(self):
        rounded = [[round(x, 2) for x in s.interval(*a)] for a in ((10, 12), (5, 6), (1, 24), (3, 30))]
        self.assertEqual(rounded, [[0.52, 0.98], [0.36, 1.0], [0.0, 0.21], [0.02, 0.27]])
        self.assertEqual(s.interval(0, 3), [0.0, 0.708])

    def test_decision(self):
        good = dict.fromkeys(["1", "2", "3", "4", "5", "6", "7a", "7b"], "go")
        self.assertEqual(s.decide(good), "GO")
        self.assertEqual(s.decide(good | {"6": "provisional"}), "PROVISIONAL GO")
        self.assertEqual(s.decide(good | {"6": "provisional", "7a": "fail"}), "PIVOT")
        self.assertEqual(s.decide(good | {"5": "fail"}), "PIVOT")
        self.assertEqual(s.decide(good | {"4": "fail", "5": "fail"}), "STOP")
        self.assertEqual(s.decide(good | {"1": "fail"}), "STOP")
        self.assertTrue(s.decide(good | {"2": "fail", "3": "fail"}).startswith("STOP"))


if __name__ == "__main__":
    unittest.main()
