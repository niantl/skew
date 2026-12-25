# Expected behaviour: late-backfill

**Provenance:** `synthetic_planted`, written by Claude Code for P8-T2, 2026-12-25, from the plan's list. **Mechanism:** placement-dependent.

**API.** An order has an item and a note. A user always sees the note they saved last.
**Migration.** The note moves from `note` to `comment`. Both versions read `comment` first and `note` second. V1 writes `note` and empties `comment`.
V2 writes `comment`. `expand` only adds an index. `backfill` copies `note` to `comment`.

**Faulty.** `backfill` has no condition, so it overwrites notes that V2 wrote before it ran. Shortest wrong order: V2 serves `change-note` between
`start_v2` and `backfill`. After that **both** versions show "leave at door". Not wrong if `change-note` comes before `start_v2` or after `backfill`,
or if V1 serves it. An abort can also follow `backfill`, and then V1 shows the old note too.

**Corrected twin.** `backfill` skips rows that have a `comment`. No order goes wrong.

**Rules:** none. **General invariants**, from the API description: `item-present`, `note-present`, `one-order`. Their author knew the defect, so they are no blind baseline.
