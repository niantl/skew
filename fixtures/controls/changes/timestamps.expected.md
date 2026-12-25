# Expected behaviour: timestamps

**Provenance:** `synthetic_planted` without a defect, written by Claude Code for P8-T3, 2026-12-25, from the plan's list.

**API.** Every answer shows when the customer was last changed.
**Change.** V2 only adds a column that no answer shows.
**Expected result:** **No divergence**, in any order of steps.

**Rules**

- `$.changed`: timestamp: { not_before: run_start }. The time of the last change; it is different in every run.
