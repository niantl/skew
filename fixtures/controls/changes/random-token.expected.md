# Expected behaviour: random-token

**Provenance:** `synthetic_planted` without a defect, written by Claude Code for P8-T3, 2026-12-25, from the plan's list.

**API.** Every answer has a new random token of 32 hexadecimal digits.
**Change.** V2 only adds a column that no answer shows.
**Expected result:** **No divergence**, in any order of steps.

**Rules**

- `$.token`: format: "[0-9a-f]{32}". A new random token in every answer.
