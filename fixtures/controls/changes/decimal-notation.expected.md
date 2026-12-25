# Expected behaviour: decimal-notation

**Provenance:** `synthetic_planted` without a defect, written by Claude Code for P8-T3, 2026-12-25, from the plan's list.

**API.** A customer has a credit.
**Change.** V2 stores it with two decimals and shows 12.50 where V1 shows 12.5.
**Expected result:** **No divergence**, in any order of steps.

**Rules**

- `$.credit`: same_number: true. A credit of 12.5 and one of 12.50 are the same amount.
