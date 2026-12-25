# Expected behaviour: batched-backfill

**Provenance:** `synthetic_planted` without a defect, written by Claude Code for P8-T3, 2026-12-25, from the plan's list.

**API.** A customer has a name and an e-mail address.
**Change.** The address moves to a new column. A trigger copies what V1 writes. The backfill works in batches of 100, skips rows that are done, and stops when nothing is left.
**Expected result:** **No divergence**, in any order of steps.

**Rules**

None.
