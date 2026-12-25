---
name: skew-evidence
description: Record an experiment, test run or measurement as Skew evidence under docs/evidence/. Use before claiming that anything passed or was measured.
---

# Record evidence

1. Run the command now, or point to an existing raw file. Never write a result from memory.
2. Save raw output in `docs/evidence/<phase>/`. Keep the real exit code (`set -o pipefail`); never cut output in a
   way that hides a failure. Keep failed runs too.
3. Remove passwords, tokens, user names and network addresses that identify the owner. Say what was removed.
4. Write the record: claim, exact command, commit (or `uncommitted`), environment, start time, raw file, status.
5. Give one status word: implemented, executed, verified, partially verified or unverified. For a check at a gate use
   PASS, FAIL, BLOCKED, PARTIAL, NOT VERIFIED or NOT APPLICABLE.
6. A "blocked" or "refused" result needs a positive control: the same probe succeeding where it should.
7. For timings, give the sample size, minimum, median, maximum, load and raw values.
8. Never edit a saved result. Rerun into a new file, and say which one replaces which.

**A summary without its raw output isn't evidence. An error, timeout or missing result is never a pass.**
