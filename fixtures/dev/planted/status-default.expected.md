# Expected behaviour: status-default

**Provenance:** `synthetic_planted`, written by Claude Code for P8-T2, 2026-12-25, from the plan's list. **Mechanism:** wrong default.

**API.** A new order is `pending` until its status is changed. A user always sees the status they set last.
**Migration.** V1 leaves `status` empty for a pending order. V2 uses a new column `state` that is never empty. A trigger copies status changes by V1.
`backfill` copies the statuses that are set.

**Faulty.** The default of `state` is `active`. Orders created by V1, before or after `expand`, are shown as `active` by V2 until their status is changed.
V1 always shows `pending`, so nothing is wrong after an abort.

**Corrected twin.** The default is `pending`. No order goes wrong.

**Rules:** none. **General invariants**, from the API description: `item-present`, `status-known`, `state-known`. Their author knew the defect, so they are no blind baseline.
