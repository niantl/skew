# Expected behaviour: undefined-order

**Provenance:** `synthetic_planted` without a defect, written by Claude Code for P8-T3, 2026-12-25, from the plan's list.

**API.** `GET /customers` gives all customers in a random order. The API does not say that the order has no meaning, so no rule allows for it.
**Change.** V2 only adds a column that no answer shows.
**Expected result:** **`INCONCLUSIVE`, not clean.** Identical runs disagree, so nothing can be compared. This control never counts under the coverage rule.

**Rules**

None.
