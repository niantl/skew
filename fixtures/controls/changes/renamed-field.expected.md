# Expected behaviour: renamed-field

**Provenance:** `synthetic_planted` without a defect, written by Claude Code for P8-T3, 2026-12-25, from the plan's list.

**API.** A customer has a name and an e-mail address.
**Change.** V2 calls the name `full_name`, in its answers and in the database. A trigger copies what V1 writes.
**Expected result:** **No divergence**, in any order of steps.

**Rules**

- `$.name`: view: { v2: $.full_name }. V2 renames the field; this is announced to clients.
