# Expected behaviour: name-split

**Provenance:** `synthetic_planted`, written by Claude Code for P8-T2, 2026-12-25, from the plan's list. **Mechanism:** wrong transformation.

**API.** A customer has a full name and a city. A user always sees the full name and city they saved last.
**Migration.** `name` becomes `first` and `rest`. V2 writes all three columns. A trigger splits what V1 writes, correctly. `backfill`
splits the names from before `expand`.

**Faulty.** `backfill` keeps only the second word as `rest`, so "Ada Maria Lovelace" becomes "Ada Maria". Wrong in every answer of V2 after `backfill`,
if the name was not written again after `expand`. V1 reads the old column and is always right, so nothing is wrong after an abort.

**Corrected twin.** `backfill` keeps everything after the first space. No order goes wrong.

**Rules:** none. **General invariants**, from the API description: `name-present`, `city-present`, `one-customer`. Their author knew the defect, so they are no blind baseline.
