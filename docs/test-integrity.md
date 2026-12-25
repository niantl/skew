# Test integrity

A failing test may be changed only if the test itself is wrong. Each change needs the owner's approval, its
own commit and a row here. Ignored tests count as failures at gates; `scripts/verify.sh` enforces that.
Skipped checks are reported as `SKIP`, never as passes.

| Date | Test | Change | Why the test was wrong | Approved by | Commit |
|---|---|---|---|---|---|

No product tests exist yet. P0 experiment scripts were corrected while being written; those corrections are
listed in `evidence/p0/network.md` and `evidence/p0/database.md`.
