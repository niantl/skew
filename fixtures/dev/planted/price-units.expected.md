# Expected behaviour: price-units

**Provenance:** `synthetic_planted`, written by Claude Code for P8-T2, 2026-12-25, from the plan's list. **Mechanism:** representation mismatch.

**API.** An order has an item and a price in whole euros. A user always sees the price they saved last.
**Migration.** V2 wants to store cents.

**Faulty.** V2 stores cents in the same column and marks the row in `unit`. `backfill` converts the other rows. V1 knows nothing of this. V1 shows 1500
for a price of 15 that V2 saved, and 1200 for the price of 12 after `backfill`, also after an abort. If V1 saves a price in a marked row, V2 shows a
hundredth of it, rounded down to 0. Not wrong while no row is marked, or once only V2 serves rows that V2 or `backfill` wrote last.

**Corrected twin.** Cents get a column of their own, V2 writes both, and a trigger converts what V1 writes. No order goes wrong.

**Rules:** none. **General invariants**, from the API description: `item-present`, `price-positive`, `one-order`. Their author knew the defect, so they are no blind baseline.
