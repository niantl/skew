# Expected behaviour: text-id

**Provenance:** `synthetic_planted` without a defect, written by Claude Code for P8-T3, 2026-12-25, from the plan's list.

**API.** A customer has an account manager with a number.
**Change.** V2 sends this number as text, under a new name.
**Expected result:** **No divergence**, in any order of steps.

**Rules**

- `$.manager_id`: view: { v2: $.manager }. V2 renames the field; this is announced to clients.
- `$.manager_id`: identity: manager. V2 sends the same number as text.
