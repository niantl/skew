# Expected behaviour: new-field

**Provenance:** `synthetic_planted` without a defect, written by Claude Code for P8-T3, 2026-12-25, from the plan's list.

**API.** A customer has a name and an e-mail address.
**Change.** V2 also shows the domain of the address.
**Expected result:** **No divergence**, in any order of steps.

**Rules**

- `$.domain`: expected: equals_serving_reference. V2 adds a field; clients of V1 ignore fields they do not know.
