# Expected behaviour: declared-rounding

**Provenance:** `synthetic_planted` without a defect, written by Claude Code for P8-T3, 2026-12-25, from the plan's list.

**API.** The monthly share is a twelfth of a yearly amount, in cents.
**Change.** V1 cuts it off, 16.66, and V2 rounds it, 16.67.
**Expected result:** **No divergence**, in any order of steps.

**Rules**

- `$.monthly`: expected: equals_serving_reference. V2 rounds to the nearest cent and V1 cuts off; this is announced to clients.
