# Expected behaviour: unordered-list

**Provenance:** `synthetic_planted` without a defect, written by Claude Code for P8-T3, 2026-12-25, from the plan's list.

**API.** `GET /customers` gives all customers. The API says that their order has no meaning.
**Change.** V1 sorts by number, V2 by name.
**Expected result:** **No divergence**, in any order of steps.

**Rules**

- `$.items`: unordered: { key: $.id }. The API promises no order for this list.
