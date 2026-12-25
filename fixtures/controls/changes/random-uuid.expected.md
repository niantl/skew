# Expected behaviour: random-uuid

**Provenance:** `synthetic_planted` without a defect, written by Claude Code for P8-T3, 2026-12-25, from the plan's list.

**API.** A customer has a random UUID.
**Change.** V2 only adds a column that no answer shows.
**Expected result:** **No divergence**, in any order of steps.

**Rules**

- `$.id`: identity: customer. The database chooses a random UUID.
